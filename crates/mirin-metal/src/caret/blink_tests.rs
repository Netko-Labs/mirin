//! The caret's blink on a fake clock: the Phase cycle, steady while the
//! person works, the restart, the rest, focus lost and found, Reduce Motion
//! and the setting.

use std::time::{Duration, Instant};

use super::{ease, opacity, Blink, Mode, Next, Place, PERIOD, REDUCED_BLINKS, RESTART, REST_AFTER};

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn place(cursor: usize, text: usize) -> Place {
    Place {
        field: 7,
        cursor,
        anchor: None,
        text,
        composing: None,
    }
}

/// One frame drawing the caret at `at`: its opacity and what it needs next.
fn frame(blink: &mut Blink, at: Place, now: Instant, mode: Mode) -> (f32, Next) {
    blink.begin();
    let opacity = blink.caret(at, now, mode);
    (opacity.alpha, blink.end())
}

#[test]
fn the_ease_is_the_phase_curve() {
    assert_eq!(ease(0.0), 0.0);
    assert!(near(ease(1.0), 1.0));
    // cubic-bezier(.6, 0, .4, 1) is symmetric about its middle, and slow at both ends.
    assert!(near(ease(0.5), 0.5));
    assert!(near(ease(0.25) + ease(0.75), 1.0));
    assert!(ease(0.1) < 0.02, "{}", ease(0.1));
    let mut last = 0.0;
    for step in 1..=20 {
        let now = ease(step as f32 / 20.0);
        assert!(now >= last, "it only rises");
        last = now;
    }
}

#[test]
fn one_cycle_is_shown_eased_out_hidden_eased_in() {
    let at = |into: u64| opacity(RESTART + ms(into), Mode::Fade);
    // Shown until 40% (500 ms): no frame, one timer to the fade.
    assert_eq!(at(0), (1.0, Next::At(RESTART + ms(500))));
    assert_eq!(at(499), (1.0, Next::At(RESTART + ms(500))));
    // The fade out runs on the display's frames, through half at its middle.
    let (start, next) = at(500);
    assert!(near(start, 1.0));
    assert_eq!(next, Next::FadeUntil(RESTART + ms(750)));
    assert!(near(at(625).0, 0.5), "{}", at(625).0);
    // Hidden from 60% to 80%: one timer.
    assert_eq!(at(750), (0.0, Next::At(RESTART + ms(1000))));
    assert_eq!(at(999).0, 0.0);
    // Eased back in by the cycle's end.
    assert_eq!(at(1000).1, Next::FadeUntil(RESTART + PERIOD));
    assert!(near(at(1000).0, 0.0));
    assert!(near(at(1125).0, 0.5));
    // The next cycle starts shown.
    assert_eq!(at(1250), (1.0, Next::At(RESTART + PERIOD + ms(500))));
}

#[test]
fn only_the_fades_ask_for_frames() {
    // Across a cycle, frames are asked for 40% of it: two fades of 250 ms.
    let framed = (0..1250)
        .filter(|into| {
            matches!(
                opacity(RESTART + ms(*into), Mode::Fade).1,
                Next::FadeUntil(_)
            )
        })
        .count();
    assert_eq!(framed, 500);
}

#[test]
fn typing_keeps_it_steady_and_it_blinks_500_ms_after_the_last_key() {
    let mut blink = Blink::default();
    let start = Instant::now();
    let mut text = 0;
    // A key every 150 ms for 3 s, each one a letter: always shown, never a frame.
    for key in 0..20 {
        let now = start + ms(150 * key);
        blink.poke(now);
        text += 1;
        let (shown, next) = frame(&mut blink, place(text, text), now, Mode::Fade);
        assert_eq!(shown, 1.0);
        assert_eq!(next, Next::At(RESTART));
    }
    let last = start + ms(150 * 19);
    // 499 ms later, still steady; at 500 ms the cycle starts, from shown.
    let at = place(text, text);
    assert_eq!(frame(&mut blink, at, last + ms(499), Mode::Fade).0, 1.0);
    let (shown, next) = frame(&mut blink, at, last + RESTART, Mode::Fade);
    assert_eq!(shown, 1.0);
    assert_eq!(next, Next::At(ms(500)), "the fade is 40% of a cycle away");
    // Halfway through the fade out.
    let (alpha, next) = frame(&mut blink, at, last + ms(1125), Mode::Fade);
    assert!(near(alpha, 0.5));
    assert_eq!(next, Next::FadeUntil(ms(125)));
    // A fade-in starts fully transparent and still needs its first presentation.
    let ink = blink.caret(at, last + ms(1500), Mode::Fade);
    assert_eq!(ink.alpha, 0.);
    assert_eq!(ink.fading_since, Some(last));
    assert_eq!(blink.end(), Next::FadeUntil(ms(250)));
}

#[test]
fn a_key_that_changes_nothing_still_restarts_it() {
    let mut blink = Blink::default();
    let start = Instant::now();
    let at = place(3, 3);
    frame(&mut blink, at, start, Mode::Fade);
    // Hidden, 1.3 s on.
    assert_eq!(frame(&mut blink, at, start + ms(1300), Mode::Fade).0, 0.0);
    // → at the end of the text: nothing moved, but a key came in.
    blink.poke(start + ms(1300));
    assert_eq!(
        frame(&mut blink, at, start + ms(1300), Mode::Fade),
        (1.0, Next::At(RESTART))
    );
}

#[test]
fn a_caret_moved_without_a_key_restarts_it() {
    // A press, a paste from the menu, an undo, the driver's value: the caret
    // or the text is somewhere new.
    let mut blink = Blink::default();
    let start = Instant::now();
    frame(&mut blink, place(3, 3), start, Mode::Fade);
    assert_eq!(
        frame(&mut blink, place(3, 3), start + ms(1300), Mode::Fade).0,
        0.0
    );
    let pasted = place(9, 9);
    assert_eq!(
        frame(&mut blink, pasted, start + ms(1300), Mode::Fade).0,
        1.0
    );
    // A selection made and gone, the same length: still a move.
    let selected = Place {
        anchor: Some(0),
        ..pasted
    };
    assert_eq!(
        frame(&mut blink, selected, start + ms(2700), Mode::Fade).0,
        1.0
    );
}

#[test]
fn it_rests_shown_after_about_ten_seconds_and_asks_for_nothing() {
    let mut blink = Blink::default();
    let start = Instant::now();
    let at = place(0, 0);
    frame(&mut blink, at, start, Mode::Fade);
    // Still blinking at 10 s, in its last cycle.
    let (_, next) = frame(&mut blink, at, start + ms(9_900), Mode::Fade);
    assert_ne!(next, Next::Rest);
    // The cycle it is in ends shown, and that is where it stays.
    let rested = RESTART + PERIOD * 8;
    assert!(rested >= REST_AFTER && rested < REST_AFTER + PERIOD);
    assert_eq!(
        opacity(rested - ms(1), Mode::Fade).1,
        Next::FadeUntil(rested)
    );
    assert!(opacity(rested - ms(1), Mode::Fade).0 > 0.99);
    assert_eq!(
        frame(&mut blink, at, start + rested, Mode::Fade),
        (1.0, Next::Rest)
    );
    assert_eq!(
        frame(&mut blink, at, start + ms(60_000), Mode::Fade),
        (1.0, Next::Rest)
    );
    // The next key wakes it.
    blink.poke(start + ms(60_000));
    assert_eq!(
        frame(&mut blink, at, start + ms(60_000), Mode::Fade).1,
        Next::At(RESTART)
    );
}

#[test]
fn focus_lost_and_found_comes_back_at_the_start() {
    let mut blink = Blink::default();
    let start = Instant::now();
    let at = place(4, 8);
    frame(&mut blink, at, start, Mode::Fade);
    assert_eq!(frame(&mut blink, at, start + ms(1300), Mode::Fade).0, 0.0);
    // The window stops being the active one (or the field loses the
    // keyboard, or text is selected): no caret drawn, nothing asked for.
    blink.begin();
    assert_eq!(blink.end(), Next::Rest);
    // Back, at the same place: shown, steady, blinking from the start.
    let back = start + ms(5_000);
    assert_eq!(
        frame(&mut blink, at, back, Mode::Fade),
        (1.0, Next::At(RESTART))
    );
    assert_eq!(frame(&mut blink, at, back + ms(1300), Mode::Fade).0, 0.0);
}

#[test]
fn composing_is_steady_until_the_text_is_committed() {
    let mut blink = Blink::default();
    let start = Instant::now();
    let composing = Place {
        composing: Some(6),
        ..place(2, 2)
    };
    for after in [0, 700, 1300, 20_000] {
        assert_eq!(
            frame(&mut blink, composing, start + ms(after), Mode::Steady),
            (1.0, Next::Rest)
        );
    }
    // Committed: the text is new, steady for 500 ms, then blinking.
    let committed = place(4, 6);
    let now = start + ms(20_100);
    assert_eq!(
        frame(&mut blink, committed, now, Mode::Fade),
        (1.0, Next::At(RESTART))
    );
    assert_eq!(
        frame(&mut blink, committed, now + ms(1300), Mode::Fade).0,
        0.0
    );
}

#[test]
fn reduce_motion_blinks_twice_hard_then_stays() {
    let mut seen = Vec::new();
    for into in (0..4000).step_by(5) {
        let (shown, next) = opacity(ms(into), Mode::Hard);
        assert!(shown == 0.0 || shown == 1.0, "no fade: {shown}");
        assert!(
            !matches!(next, Next::FadeUntil(_)),
            "never the display's frames"
        );
        if seen.last() != Some(&shown) {
            seen.push(shown);
        }
    }
    // Shown, off, on, off, on: two blinks.
    assert_eq!(seen, [1.0, 0.0, 1.0, 0.0, 1.0]);
    assert_eq!(REDUCED_BLINKS, 2);
    let after = RESTART + PERIOD * REDUCED_BLINKS;
    assert_eq!(opacity(after, Mode::Hard), (1.0, Next::Rest));
    // Off at the fade's middle, on again at the fade in's middle.
    assert_eq!(opacity(RESTART + ms(624), Mode::Hard).0, 1.0);
    assert_eq!(opacity(RESTART + ms(625), Mode::Hard).0, 0.0);
    assert_eq!(opacity(RESTART + ms(1125), Mode::Hard).0, 1.0);
}

#[test]
fn steady_never_blinks_or_asks() {
    for into in [0, 600, 1250, 1300, 9_000, 30_000] {
        assert_eq!(opacity(ms(into), Mode::Steady), (1.0, Next::Rest));
    }
}

#[test]
fn the_setting_and_a_composition_make_it_steady() {
    let _blink = super::BLINK_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _reduce = crate::pulse::REDUCE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = crate::pulse::set_reduce_motion(false);
    let _ = super::set_caret_blink(true);
    assert!(super::blinks());
    assert_eq!(super::mode(false), Mode::Fade);
    assert_eq!(super::mode(true), Mode::Steady);
    assert!(super::set_caret_blink(false), "turning it off draws again");
    assert!(!super::set_caret_blink(false));
    assert_eq!(super::mode(false), Mode::Steady);
    // Reduce Motion with the blink on: hard.
    assert!(super::set_caret_blink(true));
    let _ = crate::pulse::set_reduce_motion(true);
    assert_eq!(super::mode(false), Mode::Hard);
    let _ = crate::pulse::set_reduce_motion(false);
}
