//! mirin: the scheduler against a simulated 120 Hz display. Each refresh
//! shows one queued drawable, so a frame too many delays all later ones.
use super::*;
use std::{collections::VecDeque, rc::Rc};

thread_local!(static NOW: Cell<Option<Instant>> = const { Cell::new(None) });

pub(super) struct Clock;

impl Clock {
    pub(super) fn now() -> Instant {
        NOW.get().unwrap_or_else(Instant::now)
    }

    pub(super) fn set(now: Instant) {
        NOW.set(Some(now));
    }

    pub(super) fn advance(by: Duration) {
        Self::set(Self::now() + by);
    }
}

// Milliseconds.
const REFRESH: f64 = 1000. / 120.;
const DRAW: f64 = 1.;
const TICK: f64 = 0.3;
const MAIN_QUEUE: f64 = 0.05;
const ACKNOWLEDGE: f64 = 13.;
const DRAWABLES: usize = 3;
const PHASES: usize = 20;

struct Switch(Rc<Cell<bool>>);

impl PauseSwitch for Switch {
    fn is_paused(&self) -> bool {
        self.0.get()
    }

    fn set_paused(&self, value: bool) {
        self.0.set(value);
    }
}

/// Updates arrive `rate` times per refresh. One in `late_every` is late.
#[derive(Clone, Copy)]
struct Source {
    rate: f64,
    late_every: Option<u64>,
}

impl Source {
    fn arrivals(self, seed: u64) -> Vec<f64> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let phase = seed as f64 / PHASES as f64;
        let mut last = 0f64;
        (0..(1200. * self.rate) as usize)
            .map(|i| {
                let sent = (6. + phase + i as f64 / self.rate) * REFRESH;
                let is_late = self.late_every.is_some_and(|n| random() * (n as f64) < 1.);
                let hiccup = if is_late { 3. + 7. * random() } else { 0. };
                last = (sent + 0.8 * random() + hiccup).max(last + 0.05);
                last
            })
            .collect()
    }

    fn sent(self, seed: u64, i: usize) -> f64 {
        (6. + seed as f64 / PHASES as f64 + i as f64 / self.rate) * REFRESH
    }
}

#[derive(Default)]
struct Screen {
    gpu: f64,
    shown: VecDeque<f64>,
    acknowledge: VecDeque<(f64, Box<dyn Fn()>)>,
}

impl Screen {
    /// When the draw leaves the main thread, after any wait for a drawable.
    fn submission(&self, now: f64) -> f64 {
        let leaving = self.shown.len().checked_sub(DRAWABLES);
        leaving.map_or(now, |i| now.max(self.shown[i] + REFRESH)) + DRAW
    }

    fn show(&mut self, submitted: f64) -> f64 {
        let ready = ((submitted + self.gpu) / REFRESH).ceil() * REFRESH;
        let shown = self.shown.back().map_or(ready, |t| ready.max(t + REFRESH));
        self.shown.push_back(shown);
        shown
    }

    fn acknowledge_until(&mut self, now: f64) {
        while self.acknowledge.front().is_some_and(|(at, _)| *at <= now) {
            let (_, presented) = self.acknowledge.pop_front().expect("just seen");
            presented();
        }
    }
}

/// The time each update reached the screen, or none if a newer one did first.
fn play(arrivals: &[f64], gpu: f64) -> Vec<Option<f64>> {
    let start = Instant::now();
    let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.);
    let paused = Rc::new(Cell::new(true));
    let frames = WindowFrames::default();
    frames.replace(Some(WindowLink {
        switch: Box::new(Switch(paused.clone())),
        presentation: Some(Presentation::new(Duration::from_secs(1) / 120)),
    }));
    let mut screen = Screen {
        gpu,
        ..Default::default()
    };
    let mut seen = vec![None; arrivals.len()];
    let end = arrivals[arrivals.len() - 1] + 100.;
    let (mut free, mut tick, mut next) = (0f64, 1f64, 0);
    let (mut local, mut dirty) = (None::<f64>, None::<usize>);
    loop {
        let tick_at = (tick * REFRESH + TICK).max(free);
        let update_at = arrivals.get(next).map_or(f64::MAX, |t| t.max(free));
        let local_at = local.map_or(f64::MAX, |t| t.max(free));
        let now = tick_at.min(update_at).min(local_at);
        if now > end {
            return seen;
        }
        screen.acknowledge_until(now);
        Clock::set(at(now));
        if update_at <= now {
            // The invalidator wakes a clean window. App::flush_effects then
            // asks for a tick while the window stays dirty.
            let is_clean = dirty.replace(next).is_none();
            next += 1;
            let is_posted = is_clean && frames.wake(true);
            if frames.wake(false) || is_posted {
                local = Some(now + MAIN_QUEUE);
            }
            continue;
        }
        let is_live = if local_at <= now {
            local = None;
            frames.local_frame_pending()
        } else {
            tick = tick.max(((now - TICK) / REFRESH).floor()) + 1.;
            !paused.get()
        };
        if !is_live {
            continue;
        }
        frames.turn(
            || Some(()),
            |()| {
                let Some(update) = dirty.take() else {
                    return;
                };
                free = screen.submission(now);
                Clock::set(at(free));
                let shown = screen.show(free);
                seen[update] = Some(shown);
                if let Some(presented) = frames.track_draw() {
                    let known = shown + ACKNOWLEDGE;
                    screen.acknowledge.push_back((known, Box::new(presented)));
                }
                frames.presented();
            },
        );
    }
}

struct Summary {
    delay: f64,
    missed: f64,
}

/// Mean delay in milliseconds and the share of updates never shown, over
/// every phase between the source and the display.
fn measure(source: Source) -> Summary {
    let (mut delay, mut shown, mut updates) = (0., 0, 0);
    for seed in 0..PHASES as u64 {
        let seen = play(&source.arrivals(seed), 1. + (seed % 3) as f64);
        updates += seen.len();
        for (i, at) in seen.iter().enumerate() {
            if let Some(at) = at {
                delay += at - source.sent(seed, i);
                shown += 1;
            }
        }
    }
    Summary {
        delay: delay / shown as f64,
        missed: 1. - shown as f64 / updates as f64,
    }
}

fn steady(rate: f64) -> Source {
    Source {
        rate,
        late_every: None,
    }
}

#[test]
fn late_updates_do_not_leave_a_steady_stream_a_refresh_behind() {
    let clean = measure(steady(1.));
    assert!(clean.missed < 0.001, "missed {}", clean.missed);
    for every in [1000, 500, 200] {
        let late = measure(Source {
            rate: 1.,
            late_every: Some(every),
        });
        let extra = late.delay - clean.delay;
        assert!(extra < 1., "one in {every} late adds {extra} ms");
        // Catching up costs about one update for each late one.
        let limit = 0.001 + 1. / every as f64;
        assert!(late.missed < limit, "missed {}", late.missed);
    }
}

#[test]
fn a_faster_source_shows_its_newest_update() {
    let clean = measure(steady(1.)).delay;
    for rate in [2., 8.] {
        let fast = measure(steady(rate));
        assert!(fast.delay < clean + 3.5, "rate {rate}: {} ms", fast.delay);
        assert!((1. - fast.missed) * rate > 0.99, "drew too few frames");
    }
}

#[test]
fn a_slower_source_shows_every_update() {
    assert_eq!(measure(steady(0.5)).missed, 0.);
}
