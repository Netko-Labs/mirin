use super::*;
use sumi::{KeyDownEvent, KeyUpEvent, Keystroke, MouseButton};

const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 120);

#[test]
fn a_follow_up_wake_keeps_the_original_reason() {
    let frames = WindowFrames::default();
    frames.wake(true);
    frames.wake(false);
    assert_eq!(frames.demand.get(), Demand::Redraw);
    frames.begin_frame();
    frames.wake(false);
    frames.wake(true);
    assert_eq!(frames.demand.get(), Demand::Tick);
    frames.replace(None);
    assert_eq!(frames.demand.get(), Demand::Idle);
}

#[test]
fn a_tick_for_the_current_dirty_frame_does_not_mask_the_next_redraw() {
    let frames = WindowFrames::default();
    frames.begin_frame();
    frames.wake(false);
    frames.presented();
    frames.end_frame();
    frames.wake(true);
    assert_eq!(frames.demand.get(), Demand::Redraw);

    frames.begin_frame();
    frames.presented();
    frames.wake(false);
    frames.end_frame();
    frames.wake(true);
    assert_eq!(frames.demand.get(), Demand::Tick);
}

#[test]
fn an_isolated_draw_needs_no_settling_tick_on_a_fast_screen() {
    let frames = WindowFrames::default();
    let now = Instant::now();
    let clock = Presentation::new(PERIOD);
    frames.begin_frame();
    assert!(!frames.needs_tick(None, now));
    frames.presented();
    assert!(frames.needs_tick(None, now));
    assert!(!frames.needs_tick(Some(&clock), now));
    frames.end_frame();

    // An empty tick can stop either link.
    frames.begin_frame();
    assert!(!frames.needs_tick(Some(&clock), now));
    assert!(!frames.needs_tick(None, now));
}

#[test]
fn input_only_pauses_optional_ticks_for_a_fast_stream() {
    let frames = WindowFrames::default();
    let mut clock = Presentation::new(PERIOD);
    frames.begin_frame();
    frames.presented();
    frames.record_input(&PlatformInput::Scroll(Default::default()));
    let input = frames.last_input.get().unwrap();
    let before = input + INPUT_IDLE - Duration::from_nanos(1);
    let _ = clock.submit(before - PERIOD);
    let _ = clock.submit(before);

    assert!(clock.active(before));
    assert!(!frames.needs_tick(Some(&clock), before));
    assert!(frames.needs_tick(None, before));
    assert!(frames.needs_tick(Some(&clock), input + INPUT_IDLE));
    assert!(!frames.needs_tick(Some(&clock), before + PERIOD * 2));

    frames.wake(false);
    assert!(frames.needs_tick(Some(&clock), before));
    frames.replace(None);
    assert!(frames.last_input.get().is_none());
    frames.begin_frame();
    frames.presented();
    assert!(frames.needs_tick(Some(&clock), before));
}

#[test]
fn keys_wheels_clicks_and_drags_count_as_input_but_hovering_does_not() {
    let moved = |pressed_button| {
        PlatformInput::MouseMove(MouseMoveEvent {
            pressed_button,
            ..Default::default()
        })
    };
    let keystroke = Keystroke::default();
    let key_up = PlatformInput::KeyUp(KeyUpEvent {
        keystroke: keystroke.clone(),
        key_code: None,
    });
    let key_down = PlatformInput::KeyDown(KeyDownEvent {
        keystroke,
        is_held: false,
        prefer_character_input: false,
        key_code: None,
    });
    for (event, counts) in [
        (key_down, true),
        (PlatformInput::Scroll(Default::default()), true),
        (PlatformInput::MouseDown(Default::default()), true),
        (PlatformInput::MouseUp(Default::default()), true),
        (moved(Some(MouseButton::Left)), true),
        (moved(None), false),
        (key_up, false),
    ] {
        let frames = WindowFrames::default();
        frames.record_input(&event);
        assert_eq!(frames.last_input.get().is_some(), counts, "{event:?}");
    }
}

#[test]
fn a_follow_up_tick_waits_until_the_queued_draw_can_satisfy_it() {
    let frames = WindowFrames::default();
    let clock = Presentation::new(PERIOD);
    let now = Instant::now();
    frames.wake(true);
    frames.local.set(true);
    assert!(frames.turn_in_progress());
    frames.wake(false);
    assert_eq!(frames.demand.get(), Demand::Redraw);
    frames.begin_frame();
    assert!(frames.turn_in_progress());
    frames.wake(false);
    assert!(
        frames.needs_tick(Some(&clock), now),
        "throttling must retry"
    );
    frames.presented();
    assert!(!frames.needs_tick(Some(&clock), now));
    frames.end_frame();
    assert!(!frames.turn_in_progress());
}

#[test]
fn animation_or_new_damage_keeps_a_paused_link_live_after_presentation() {
    let clock = Presentation::new(PERIOD);
    let now = Instant::now();
    for redraw in [false, true] {
        let frames = WindowFrames::default();
        frames.begin_frame();
        frames.presented();
        frames.wake(redraw);
        frames.end_frame();
        assert!(frames.needs_tick(Some(&clock), now));
        assert!(frames.needs_tick(None, now));
        frames.begin_frame();
        frames.presented();
        assert!(!frames.needs_tick(Some(&clock), now));
    }
}

#[test]
fn native_tick_or_detach_cancels_an_outstanding_local_turn() {
    let frames = WindowFrames::default();
    frames.local.set(true);
    frames.begin_frame();
    frames.wake(false);
    assert!(!frames.local_frame_pending());
    frames.local.set(true);
    frames.replace(None);
    assert!(!frames.local_frame_pending());
    assert!(!frames.wake(true), "a hidden window never draws locally");
}
