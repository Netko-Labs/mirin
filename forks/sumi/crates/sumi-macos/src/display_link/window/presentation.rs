//! mirin: decide when a window faster than 60 Hz draws, and when a stream
//! gives up an update so that later ones are shown sooner.

use super::queue::Queue;
use std::time::{Duration, Instant};

// mirin: a skipped tick can cost an update. Ask for a run of stale draws,
// and skip at most one tick a second.
const STALE_DRAWS: u32 = 8;
const SKIP_EVERY: Duration = Duration::from_secs(1);
// Draws in a row at the display's rate that make a steady stream.
const STEADY: u32 = 8;

/// Waiting for an update from `newer` on, or for `until`.
struct Hold {
    newer: Instant,
    until: Instant,
}

pub(super) struct Presentation {
    period: Duration,
    previous: Option<Instant>,
    next: Option<Instant>,
    queue: Queue,
    streak: u32,
    stale: u32,
    skipped_at: Option<Instant>,
    hold: Option<Hold>,
}

impl Presentation {
    pub(super) fn new(period: Duration) -> Self {
        Self {
            period,
            previous: None,
            next: None,
            queue: Queue::new(period),
            streak: 0,
            stale: 0,
            skipped_at: None,
            hold: None,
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

    /// The last turn was given up, so the next update can draw on arrival.
    pub(super) fn is_holding(&self) -> bool {
        self.hold.is_some()
    }

    pub(super) fn active(&self, now: Instant) -> bool {
        self.next.is_some() && self.recent(now)
    }

    /// True when a redraw should wait for a later turn. `asked` is when the
    /// newest update arrived, unless a running draw asked for it.
    pub(super) fn defer(&mut self, now: Instant, asked: Option<Instant>) -> bool {
        if self.crowded(now) {
            return true;
        }
        if let Some(hold) = &self.hold {
            if now < hold.until && asked.is_none_or(|at| at < hold.newer) {
                return true;
            }
            self.hold = None;
            return false;
        }
        let is_steady = self.streak >= STEADY && self.active(now);
        self.hold = if self.queue.is_behind(now, is_steady) {
            // A source faster than the screen has to miss a refresh too.
            Some(Hold {
                newer: now + self.period * 3 / 4,
                until: now + self.period * 3 / 2,
            })
        } else if self.skip(now, asked) {
            Some(Hold {
                newer: now,
                until: now,
            })
        } else {
            return false;
        };
        self.stale = 0;
        true
    }

    // mirin: one late update can move a steady stream onto the display's
    // ticks, where each draw waits for most of a refresh. Give up one tick
    // so the stream can draw on arrival again. A faster source always has a
    // recent update and never gets here.
    fn skip(&mut self, now: Instant, asked: Option<Instant>) -> bool {
        if !self.active(now) || asked.is_none_or(|at| now < at + self.period / 2) {
            self.stale = 0;
            return false;
        }
        self.stale += 1;
        if self.stale < STALE_DRAWS || self.skipped_at.is_some_and(|at| now < at + SKIP_EVERY) {
            return false;
        }
        self.skipped_at = Some(now);
        true
    }

    pub(super) fn submit(
        &mut self,
        now: Instant,
    ) -> Option<impl Fn(Duration) + Send + Sync + use<>> {
        let track = self.recent(now);
        self.count(now, track);
        self.previous = Some(now);
        self.next = track.then(|| {
            let slot = self.next.unwrap_or(now).clamp(now, now + self.period / 2);
            slot + self.period
        });
        self.queue.submit(now, track)
    }
}
