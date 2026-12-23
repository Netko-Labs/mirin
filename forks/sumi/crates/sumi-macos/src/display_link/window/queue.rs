//! mirin: when the display holds a frame for a second refresh, a stream at
//! the display's own rate stays that far behind until a frame is given up.
//! Metal says when each sampled frame was shown, which gives the queue away.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const SAMPLE_EVERY: u64 = 8;
// Outside a stream, sample just enough to learn the shortest wait.
const SAMPLE_IDLE: Duration = Duration::from_millis(500);
// One slow frame is not a queue.
const LATE_SAMPLES: u32 = 2;
const RETRY: Duration = Duration::from_millis(250);
const RETRY_MAX: Duration = Duration::from_secs(8);

/// An update given up to shorten the queue, until a later frame shows
/// whether it helped.
struct Attempt {
    after: u64,
    wait: Duration,
}

pub(super) struct Queue {
    period: Duration,
    submitted: u64,
    sampled_at: Option<Instant>,
    // The sequence number above 32 bits of wait in microseconds.
    newest: Arc<AtomicU64>,
    checked: u64,
    shortest: Option<Duration>,
    late: u32,
    attempt: Option<Attempt>,
    retry_at: Option<Instant>,
    retry: Duration,
}

impl Queue {
    pub(super) fn new(period: Duration) -> Self {
        Self {
            period,
            submitted: 0,
            sampled_at: None,
            newest: Arc::default(),
            checked: 0,
            shortest: None,
            late: 0,
            attempt: None,
            retry_at: None,
            retry: RETRY,
        }
    }

    /// Count a frame. A sampled one returns a callback for the time between
    /// its submission and the refresh that showed it.
    pub(super) fn submit(
        &mut self,
        now: Instant,
        is_streaming: bool,
    ) -> Option<impl Fn(Duration) + Send + Sync + use<>> {
        self.submitted += 1;
        let is_due = if is_streaming {
            self.submitted.is_multiple_of(SAMPLE_EVERY)
        } else {
            self.sampled_at.is_none_or(|at| now >= at + SAMPLE_IDLE)
        };
        if !is_due {
            return None;
        }
        self.sampled_at = Some(now);
        let sequence = self.submitted << 32;
        let newest = self.newest.clone();
        Some(move |wait: Duration| {
            let wait = wait.as_micros().min(u32::MAX.into()) as u64;
            // No other data is published with this monotonic value.
            newest.fetch_max(sequence | wait, Ordering::Relaxed);
        })
    }

    /// Learn from the newest sample. True when a steady stream should give
    /// up one update.
    pub(super) fn is_behind(&mut self, now: Instant, is_steady: bool) -> bool {
        let newest = self.newest.load(Ordering::Relaxed);
        let sequence = newest >> 32;
        if sequence == self.checked {
            return false;
        }
        self.checked = sequence;
        let wait = Duration::from_micros(newest & u64::from(u32::MAX));
        let shortest = self.shortest.map_or(wait, |least| least.min(wait));
        self.shortest = Some(shortest);
        // Without a queue the wait varies by less than one refresh. Leave
        // some room for a draw that finishes a little early.
        let is_long = wait >= shortest + self.period * 7 / 8;
        if let Some(attempt) = &self.attempt {
            if sequence <= attempt.after {
                return false;
            }
            let has_helped = !is_long || wait + self.period / 2 < attempt.wait;
            self.retry = if has_helped {
                RETRY
            } else {
                (self.retry * 2).min(RETRY_MAX)
            };
            self.attempt = None;
        }
        if !is_steady || !is_long {
            self.late = 0;
            return false;
        }
        self.late += 1;
        if self.late < LATE_SAMPLES || self.retry_at.is_some_and(|at| now < at + self.retry) {
            return false;
        }
        self.late = 0;
        self.retry_at = Some(now);
        self.attempt = Some(Attempt {
            after: self.submitted,
            wait,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 120);

    /// Stream `frames` frames that each wait for `wait`. Returns the ones
    /// that gave up an update.
    fn stream(queue: &mut Queue, now: &mut Instant, frames: u32, wait: Duration) -> Vec<u32> {
        let mut given_up = Vec::new();
        for i in 0..frames {
            if queue.is_behind(*now, true) {
                given_up.push(i);
            } else if let Some(shown) = queue.submit(*now, true) {
                shown(wait);
            }
            *now += PERIOD;
        }
        given_up
    }

    #[test]
    fn a_wait_within_one_refresh_is_not_a_queue() {
        let (mut queue, mut now) = (Queue::new(PERIOD), Instant::now());
        for wait in [PERIOD, PERIOD * 9 / 5, PERIOD * 3 / 2] {
            assert!(stream(&mut queue, &mut now, 120, wait).is_empty());
        }
    }

    #[test]
    fn a_full_extra_refresh_gives_up_one_update() {
        let (mut queue, mut now) = (Queue::new(PERIOD), Instant::now());
        assert!(stream(&mut queue, &mut now, 16, PERIOD).is_empty());
        assert_eq!(stream(&mut queue, &mut now, 18, PERIOD * 2).len(), 1);
        assert!(stream(&mut queue, &mut now, 240, PERIOD).is_empty());
    }

    #[test]
    fn one_slow_frame_is_not_a_queue() {
        let (mut queue, mut now) = (Queue::new(PERIOD), Instant::now());
        for _ in 0..10 {
            assert!(stream(&mut queue, &mut now, 8, PERIOD).is_empty());
            assert!(stream(&mut queue, &mut now, 8, PERIOD * 2).is_empty());
        }
    }

    #[test]
    fn a_wait_that_never_shortens_is_tried_less_and_less() {
        let (mut queue, mut now) = (Queue::new(PERIOD), Instant::now());
        assert!(stream(&mut queue, &mut now, 8, PERIOD).is_empty());
        let given_up = stream(&mut queue, &mut now, 120 * 60, PERIOD * 3);
        assert!((8..=13).contains(&given_up.len()), "{given_up:?}");
        assert!(given_up[given_up.len() - 1] - given_up[given_up.len() - 2] >= 120 * 8);
    }

    #[test]
    fn an_unsteady_window_never_gives_up_an_update() {
        let (mut queue, mut now) = (Queue::new(PERIOD), Instant::now());
        for i in 0..240 {
            assert!(!queue.is_behind(now, false));
            if let Some(shown) = queue.submit(now, true) {
                shown(if i < 16 { PERIOD } else { PERIOD * 3 });
            }
            now += PERIOD;
        }
    }

    #[test]
    fn a_slower_window_is_sampled_twice_a_second() {
        let (mut queue, now) = (Queue::new(PERIOD), Instant::now());
        let sampled = (0..120).filter(|i| queue.submit(now + PERIOD * 2 * *i, false).is_some());
        assert_eq!(sampled.count(), 4);
    }

    #[test]
    fn an_old_sample_cannot_replace_a_newer_one() {
        let (mut queue, now) = (Queue::new(PERIOD), Instant::now());
        let shown: Vec<_> = (0..16).filter_map(|_| queue.submit(now, true)).collect();
        shown[1](PERIOD);
        shown[0](PERIOD * 3);
        assert!(!queue.is_behind(now, true));
        assert_eq!(queue.shortest, Some(Duration::from_micros(8333)));
    }
}
