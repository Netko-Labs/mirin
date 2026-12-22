//! mirin: a full Metal queue can leave the main thread waiting for a
//! drawable while new input piles up. Coalesce one turn of redraws when
//! the window stays behind. Only the acknowledgement crosses threads.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

// Match MetalRenderer::configure_layer. Sample one submission in eight.
// A late callback is only a hint, so require two consecutive late samples.
const DRAWABLES: u64 = 3;
const SAMPLE_EVERY: u64 = 8;
const RETRY: Duration = Duration::from_millis(500);

// mirin: a skipped tick can cost an update. Ask for a run of stale draws,
// and skip at most one tick a second.
const STALE_DRAWS: u32 = 8;
const SKIP_EVERY: Duration = Duration::from_secs(1);
// Draws in a row at the display's rate that make a steady stream.
const STEADY: u32 = 8;

pub(super) struct Presentation {
    period: Duration,
    previous: Option<Instant>,
    next: Option<Instant>,
    submitted: u64,
    displayed: Arc<AtomicU64>,
    late: Option<u64>,
    yielded: Option<Instant>,
    streak: u32,
    stale: u32,
    skipped_at: Option<Instant>,
    skipping: bool,
}

impl Presentation {
    pub(super) fn new(period: Duration) -> Self {
        Self {
            period,
            previous: None,
            next: None,
            submitted: 0,
            displayed: Arc::default(),
            late: None,
            yielded: None,
            streak: 0,
            stale: 0,
            skipped_at: None,
            skipping: false,
        }
    }

    fn recent(&self, now: Instant) -> bool {
        self.previous
            .is_some_and(|at| now.duration_since(at) <= self.period * 3 / 2)
    }

    // mirin: a paused link can start a burst locally. Once a deadline
    // exists, either link state can draw up to half a period early.
    // Charge the draw to its original slot so pausing adds no extra frame.
    pub(super) fn ready(&self, now: Instant, paused: bool) -> bool {
        !self.crowded(now) && self.next.map_or(paused, |due| now + self.period / 2 >= due)
    }

    // mirin: a second drawable in one refresh delays every later frame of a
    // steady stream. A slower window can draw an echo right after its key.
    fn crowded(&self, now: Instant) -> bool {
        self.streak >= STEADY && self.previous.is_some_and(|at| now < at + self.period / 2)
    }

    // mirin: one late update halves a full streak and leaves it steady.
    fn count(&mut self, now: Instant, track: bool) {
        self.streak = if track {
            (self.streak + 1).min(STEADY * 2)
        } else if self.previous.is_some_and(|at| now < at + self.period * 4) {
            self.streak / 2
        } else {
            0
        };
    }

    /// The last tick was given up, so the next update can draw on arrival.
    pub(super) fn skipping(&self) -> bool {
        self.skipping
    }

    pub(super) fn active(&self, now: Instant) -> bool {
        self.next.is_some() && self.recent(now)
    }

    /// True when a redraw should wait for a later turn. `asked` is when the
    /// newest update arrived, unless a running draw asked for it.
    pub(super) fn defer(&mut self, now: Instant, asked: Option<Instant>) -> bool {
        self.crowded(now) || self.skip(now, asked) || self.backlogged(now)
    }

    // mirin: one late update can move a steady stream onto the display's
    // ticks, where each draw waits for most of a refresh. Give up one tick
    // so the stream can draw on arrival again. A faster source always has a
    // recent update and never gets here.
    fn skip(&mut self, now: Instant, asked: Option<Instant>) -> bool {
        if std::mem::take(&mut self.skipping) {
            return false;
        }
        if !self.active(now) || asked.is_none_or(|at| now < at + self.period / 2) {
            self.stale = 0;
            return false;
        }
        self.stale += 1;
        if self.stale < STALE_DRAWS || self.skipped_at.is_some_and(|at| now < at + SKIP_EVERY) {
            return false;
        }
        self.stale = 0;
        self.skipped_at = Some(now);
        self.skipping = true;
        true
    }

    fn backlogged(&mut self, now: Instant) -> bool {
        // Look once the sampled drawable and its two successors could
        // occupy every slot. No synchronization on intervening frames.
        let Some(sample) = self.submitted.checked_sub(DRAWABLES - 1) else {
            return false;
        };
        if sample < SAMPLE_EVERY
            || !sample.is_multiple_of(SAMPLE_EVERY)
            || self.displayed.load(Ordering::Relaxed) >= sample
        {
            return false;
        }
        if let Some(start) = self.yielded {
            let elapsed = now.duration_since(start);
            if elapsed < RETRY {
                // A native tick can race the local turn. Acknowledgement
                // or a bounded timeout releases either callback.
                return elapsed < self.period * 3 / 2
                    && self.previous.is_some_and(|at| at <= start);
            }
        }
        if !self.active(now) {
            return false;
        }
        if self.late.replace(sample) != Some(sample - SAMPLE_EVERY) {
            return false;
        }
        self.late = None;
        self.yielded = Some(now);
        true
    }

    pub(super) fn submit(&mut self, now: Instant) -> Option<impl Fn() + Send + Sync + use<>> {
        let track = self.recent(now);
        self.count(now, track);
        self.previous = Some(now);
        // Avoid callbacks on isolated draws and slower streams such as
        // 60 Hz updates on a 120 Hz screen.
        if !track {
            self.next = None;
            self.late = None;
            return None;
        }
        let slot = self.next.unwrap_or(now).clamp(now, now + self.period / 2);
        self.next = Some(slot + self.period);
        self.submitted += 1;
        if !self.submitted.is_multiple_of(SAMPLE_EVERY) {
            return None;
        }
        let sequence = self.submitted;
        let displayed = self.displayed.clone();
        Some(move || {
            // A later presentation also retires any dropped predecessors.
            // No other data is published with this monotonic counter.
            displayed.fetch_max(sequence, Ordering::Relaxed);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_nanos(1_000_000_000 / 120);

    #[test]
    fn slower_updates_and_an_idle_restart_need_no_feedback() {
        let mut queue = Presentation::new(TICK);
        let start = Instant::now();
        for i in 0..60 {
            let now = start + TICK * (i * 2);
            assert!(!queue.backlogged(now));
            assert!(queue.submit(now).is_none());
            assert!(!queue.active(now));
            assert!(!queue.ready(now, false));
            assert!(queue.ready(now, true));
        }
        assert!(queue.submit(start + TICK * 119).is_none());
        assert!(queue.active(start + TICK * 119));
        assert!(queue.submit(start + TICK * 121).is_none());
    }

    #[test]
    fn a_local_turn_cannot_repeatedly_cut_the_period_in_half() {
        let mut queue = Presentation::new(TICK);
        let now = Instant::now();
        let _ = queue.submit(now);
        let _ = queue.submit(now + TICK);
        let early = now + TICK + TICK / 2 + Duration::from_nanos(1);
        assert!(queue.active(early));
        assert!(queue.ready(early, true));
        assert!(queue.ready(early, false));
        let _ = queue.submit(early);
        for paused in [true, false] {
            assert!(!queue.ready(early + TICK / 2, paused));
            assert!(queue.ready(early + TICK, paused));
        }
        assert!(!queue.active(early + TICK * 2));
    }

    // Drive each slot through the real callback order. The first draw
    // after idle is untracked. The next two samples are at 8 and 16.
    fn fill(queue: &mut Presentation, start: Instant) -> (Instant, Vec<impl Fn() + use<>>) {
        let mut callbacks = Vec::new();
        for i in 0..19 {
            let now = start + TICK * i;
            assert!(!queue.backlogged(now));
            assert!(
                !queue.backlogged(now),
                "a duplicate callback is not a new sample"
            );
            let feedback = queue.submit(now);
            assert_eq!(feedback.is_some(), i == 8 || i == 16);
            callbacks.extend(feedback);
        }
        (start + TICK * 19, callbacks)
    }

    #[test]
    fn missing_feedback_cannot_starve_redraws() {
        let mut queue = Presentation::new(TICK);
        let (held, _) = fill(&mut queue, Instant::now());
        assert!(queue.backlogged(held));
        assert!(queue.backlogged(held + TICK / 4));
        assert!(queue.backlogged(held + TICK));
        assert!(!queue.backlogged(held + TICK * 3 / 2));
        for i in 2..=60 {
            let now = held + TICK * i;
            assert!(!queue.backlogged(now));
            let _ = queue.submit(now);
        }
        // Keeping a full queue past the cooldown permits another yield.
        assert!((61..=80).any(|i| {
            let now = held + TICK * i;
            if queue.backlogged(now) {
                return true;
            }
            let _ = queue.submit(now);
            false
        }));
    }

    #[test]
    fn a_late_presentation_releases_a_hold_and_retires_dropped_predecessors() {
        let mut queue = Presentation::new(TICK);
        let (held, callbacks) = fill(&mut queue, Instant::now());
        assert!(queue.backlogged(held));
        callbacks[1]();
        callbacks[0]();
        assert!(!queue.backlogged(held + TICK / 2));
        assert_eq!(queue.displayed.load(Ordering::Relaxed), 16);
    }

    #[test]
    fn isolated_late_samples_do_not_trigger_a_hold() {
        let mut queue = Presentation::new(TICK);
        let start = Instant::now();
        for i in 0..120 {
            let now = start + TICK * i;
            assert!(!queue.backlogged(now));
            if let Some(retire) = queue.submit(now)
                && i % 16 == 0
            {
                retire();
            }
        }
    }

    #[test]
    fn feedback_from_a_detached_display_cannot_retire_new_drawables() {
        let start = Instant::now();
        let (_, old) = fill(&mut Presentation::new(TICK), start);
        let mut current = Presentation::new(TICK);
        let (held, _) = fill(&mut current, start);
        old[1]();
        assert!(current.backlogged(held));
    }
}
