//! The caret's blink: a fade in and out on a cycle (Phase), steady while the
//! person works, and still once they have stopped for a while.
//!
//! The caret's opacity follows a 1,250 ms cycle: shown until 40% of it,
//! eased out to nothing by 60% (`cubic-bezier(.6, 0, .4, 1)`), hidden until
//! 80%, and eased back in by its end. It only fades: its width, height and
//! colour never change. Its place is never animated: it moves with each
//! letter in the frame the letter appears, and jumps (a press, the arrows,
//! Home, End) are instant.
//!
//! It stays solid while keys come in and while the caret or the text
//! changes (`Blink::poke`, and a caret drawn somewhere new: `Blink::caret`),
//! and blinks again `RESTART` after the last of them, from the cycle's
//! shown start; a field taking the keyboard (or a window becoming the
//! active one) restarts it the same way. After `REST_AFTER` with nothing
//! new it stops, shown, at the end of the cycle it is in, and asks for no
//! frame until the next event: a blinking caret wakes the GPU twice a
//! second, and nothing should blink past 5 s with no way to stop it (WCAG
//! 2.2.2).
//!
//! Sumi presents a fading quad at the display rate (`Next::FadeUntil`).
//! Only transitions between fades and holds wake the view (`wake.rs`).
//! Under Reduce Motion (`pulse::reduced`) there is no fade. The caret
//! blinks twice as a hard on and off at the same rhythm, then stays.
//! With the host's caret blink off (`{"caretBlink":
//! false}` from the driver, or `MIRIN_METAL_CARET_BLINK=0` as it starts),
//! while an input method composes, and under a check (whose frames must
//! settle), the caret is steady. A host that does this says
//! `"caretBlink":true` in its `protocol` line.
// conventions: >300 lines — the cycle and who restarts it are one state; split when next touched

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// In the host binary while its carets blink (`caretBlink`).
pub const CARET_BLINK_MARKER: &str = "MIRIN_METAL_CARET_BLINK";

/// One blink, shown and hidden (`--caret-blink-period`).
pub(crate) const PERIOD: Duration = Duration::from_millis(1250);
/// The fade out starts (`--caret-blink-hold`), in percent of the cycle.
pub(crate) const FADE_OUT_FROM: u32 = 40;
/// The caret is gone (`--caret-blink-gone`).
pub(crate) const HIDDEN_FROM: u32 = 60;
/// The fade in starts (`--caret-blink-back`).
pub(crate) const FADE_IN_FROM: u32 = 80;
/// Both fades' curve, `cubic-bezier(.6, 0, .4, 1)` (`--caret-blink-ease`).
pub(crate) const EASE: (f32, f32, f32, f32) = (0.6, 0.0, 0.4, 1.0);
/// Steady after the last key or caret move, before it blinks again (`--caret-steady`).
pub(crate) const RESTART: Duration = Duration::from_millis(500);
/// With nothing new for this long it stops, shown (`--caret-rest`).
pub(crate) const REST_AFTER: Duration = Duration::from_secs(10);
/// Under Reduce Motion: hard blinks before it stays (`--caret-blink-reduced`).
pub(crate) const REDUCED_BLINKS: u32 = 2;

/// How the caret blinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Fades out and in (Phase).
    Fade,
    /// Reduce Motion: a hard on and off, twice, then steady.
    Hard,
    /// Never: the setting is off, an input method composes, a check runs.
    Steady,
}

/// What the caret needs next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Present the scene until this offset, then draw the hold once.
    FadeUntil(Duration),
    /// A frame this far after the restart point: it holds until then.
    At(Duration),
    /// Nothing: it is steady until something happens.
    Rest,
}

/// The caret's opacity `elapsed` after it last restarted, and what it needs next.
pub(crate) fn opacity(elapsed: Duration, mode: Mode) -> (f32, Next) {
    if mode == Mode::Steady {
        return (1.0, Next::Rest);
    }
    if elapsed < RESTART {
        return (1.0, Next::At(RESTART));
    }
    let blinking = elapsed - RESTART;
    let cycle = (blinking.as_nanos() / PERIOD.as_nanos()) as u32;
    let cycles = match mode {
        Mode::Hard => REDUCED_BLINKS,
        _ => rest_cycles(),
    };
    if cycle >= cycles {
        return (1.0, Next::Rest);
    }
    let start = RESTART + PERIOD * cycle;
    let within = blinking - PERIOD * cycle;
    let (opacity, next) = match mode {
        Mode::Hard => hard(within),
        _ => fade(within),
    };
    let next = match next {
        Next::At(point) => Next::At(start + point),
        Next::FadeUntil(point) => Next::FadeUntil(start + point),
        next => next,
    };
    (opacity, next)
}

/// A point of the cycle, `percent` of the way through it.
fn point(percent: u32) -> Duration {
    PERIOD * percent / 100
}

/// How far `within` is from `from` to `to` (points of the cycle), 0–1.
fn between(within: Duration, from: Duration, to: Duration) -> f32 {
    (within.saturating_sub(from).as_secs_f64() / (to - from).as_secs_f64()) as f32
}

/// Phase: shown, eased out, hidden, eased in (`Next::At` within the cycle).
fn fade(within: Duration) -> (f32, Next) {
    let (out, gone, back) = (
        point(FADE_OUT_FROM),
        point(HIDDEN_FROM),
        point(FADE_IN_FROM),
    );
    if within < out {
        (1.0, Next::At(out))
    } else if within < gone {
        (
            1.0 - ease(between(within, out, gone)),
            Next::FadeUntil(gone),
        )
    } else if within < back {
        (0.0, Next::At(back))
    } else {
        (ease(between(within, back, PERIOD)), Next::FadeUntil(PERIOD))
    }
}

/// Reduce Motion: off and on where each fade is halfway, with no fade.
fn hard(within: Duration) -> (f32, Next) {
    let off = point((FADE_OUT_FROM + HIDDEN_FROM) / 2);
    let on = point((FADE_IN_FROM + 100) / 2);
    if within < off {
        (1.0, Next::At(off))
    } else if within < on {
        (0.0, Next::At(on))
    } else {
        (1.0, Next::At(PERIOD))
    }
}

/// The cycles that start before `REST_AFTER`: the last ends shown, at or after it.
fn rest_cycles() -> u32 {
    let blinking = REST_AFTER.saturating_sub(RESTART);
    blinking.as_nanos().div_ceil(PERIOD.as_nanos()) as u32
}

/// `cubic-bezier(EASE)` at `x` (0–1): the curve's y where its x is `x`.
pub(crate) fn ease(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (x1, y1, x2, y2) = EASE;
    let bezier = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    // x rises with t on [0, 1] (both x control points are inside it).
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = (low + high) / 2.0;
        if bezier(x1, x2, mid) < x {
            low = mid;
        } else {
            high = mid;
        }
    }
    bezier(y1, y2, (low + high) / 2.0)
}

/// Where the caret was last drawn: a change is the person working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    /// The field it is in (a hash of its id).
    pub(crate) field: u64,
    pub(crate) cursor: usize,
    pub(crate) anchor: Option<usize>,
    /// The text's length in bytes, and the composition's.
    pub(crate) text: usize,
    pub(crate) composing: Option<usize>,
}

/// Only an active fade carries the clock origin into Sumi's presentation loop.
#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub(crate) alpha: f32,
    pub(crate) fading_since: Option<Instant>,
}

/// A window's caret: where it was drawn, and since when it blinks.
#[derive(Debug, Default)]
pub(crate) struct Blink {
    /// The caret as the last frame drew it; `None` while no caret shows.
    drawn: Option<Place>,
    /// The caret this frame drew.
    this_frame: Option<Place>,
    /// The last key, press or change: the restart point.
    since: Option<Instant>,
    /// What the caret drawn this frame needs next.
    next: Option<Next>,
    /// Whether this frame drew the fields around it anew, caret or none.
    is_known: bool,
}

impl Blink {
    /// A frame starts: no caret drawn yet.
    pub(crate) fn begin(&mut self) {
        self.this_frame = None;
        self.next = None;
        self.is_known = false;
    }

    /// A key came in, or a press in a field: steady, and blinking again later.
    pub(crate) fn poke(&mut self, now: Instant) {
        self.since = Some(now);
    }

    /// The caret is drawn at `place` this frame: its opacity, restarting
    /// when it is new or has moved (a field took the keyboard, the text changed).
    pub(crate) fn caret(&mut self, place: Place, now: Instant, mode: Mode) -> Ink {
        if self.drawn != Some(place) {
            self.since = Some(now);
        }
        self.this_frame = Some(place);
        self.is_known = true;
        let since = *self.since.get_or_insert(now);
        let (opacity, next) = opacity(now.saturating_duration_since(since), mode);
        self.next = Some(match next {
            Next::At(after) => Next::At((since + after).saturating_duration_since(now)),
            Next::FadeUntil(after) => {
                Next::FadeUntil((since + after).saturating_duration_since(now))
            }
            Next::Rest => Next::Rest,
        });
        Ink {
            alpha: opacity,
            fading_since: matches!(next, Next::FadeUntil(_)).then_some(since),
        }
    }

    /// The fields where it was last drawn are drawn anew.
    pub(crate) fn look(&mut self) {
        self.is_known = true;
    }

    /// Whether this frame says if a caret shows: one that draws other parts
    /// of the window over the last leaves it as it was.
    pub(crate) fn is_known(&self) -> bool {
        self.is_known
    }

    /// The frame is built: what the caret needs next (delays from now).
    /// A frame that drew no caret forgets it: the next one shown restarts.
    pub(crate) fn end(&mut self) -> Next {
        self.drawn = self.this_frame;
        if self.drawn.is_none() {
            self.since = None;
        }
        self.next.take().unwrap_or(Next::Rest)
    }
}

/// The host's caret blink: unset (0), off (1), on (2). The host's, as
/// Reduce Motion is (`pulse.rs`).
static BLINK: AtomicU8 = AtomicU8::new(0);

/// Whether carets blink: the driver's word, else `MIRIN_METAL_CARET_BLINK`
/// (`0` is off), else on.
pub(crate) fn blinks() -> bool {
    match BLINK.load(Ordering::Relaxed) {
        0 => std::env::var("MIRIN_METAL_CARET_BLINK").map_or(true, |value| value != "0"),
        said => said == 2,
    }
}

/// The driver turned the caret blink on or off (`{"caretBlink":…}`).
/// Whether carets now draw otherwise: the window renders again then.
pub(crate) fn set_caret_blink(on: bool) -> bool {
    let was = blinks();
    BLINK.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    blinks() != was
}

/// How a caret blinks now: `composing` while an input method composes.
pub(crate) fn mode(composing: bool) -> Mode {
    if composing || !blinks() || crate::check::enabled() {
        Mode::Steady
    } else if crate::pulse::reduced() {
        Mode::Hard
    } else {
        Mode::Fade
    }
}

/// Held by a test that turns the blink off, and by one that needs it on.
#[cfg(test)]
pub(crate) static BLINK_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
#[path = "blink_tests.rs"]
mod tests;
