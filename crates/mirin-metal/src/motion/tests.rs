use std::sync::mpsc;
use std::time::{Duration, Instant};

use sumi::{px, size, TestAppContext};

use super::*;
use crate::events::EventSender;
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn at_left(left: f32) -> Place {
    Place {
        top: Some(8.0),
        left: Some(left),
        right: None,
        bottom: None,
        opacity: 1.0,
    }
}

#[test]
fn only_a_positive_finite_transition_counts_and_it_is_capped() {
    let mut props = ViewProps::default();
    assert_eq!(transition_ms(&props), None);
    props.transition_ms = Some(0.0);
    assert_eq!(transition_ms(&props), None);
    props.transition_ms = Some(f32::INFINITY);
    assert_eq!(transition_ms(&props), None);
    props.transition_ms = Some(180.0);
    assert_eq!(transition_ms(&props), Some(180.0));
    props.transition_ms = Some(9000.0);
    assert_eq!(transition_ms(&props), Some(MAX_MS));
}

#[test]
fn appearing_does_not_animate() {
    let motions = Motions::default();
    let now = Instant::now();
    assert_eq!(
        motions.place("side", at_left(-300.0), 180.0, now, false),
        (at_left(-300.0), false)
    );
    assert_eq!(motions.moving("side"), Some(false));
}

#[test]
fn a_new_place_is_eased_to_and_then_no_frame_is_asked_for() {
    let motions = Motions::default();
    let start = Instant::now();
    motions.place("side", at_left(-300.0), 200.0, start, false);
    let (first, moving) = motions.place("side", at_left(8.0), 200.0, start, false);
    assert!(moving, "the change starts a motion");
    assert_eq!(first.left, Some(-300.0), "from where it was drawn");
    // Halfway in time, 87.5% of the way there.
    let (half, moving) = motions.place("side", at_left(8.0), 200.0, start + ms(100), false);
    assert!(moving);
    let left = half.left.unwrap_or_default();
    assert!((left - (-300.0 + 308.0 * 0.875)).abs() < 0.5, "{left}");
    // Arrived: at the target, and it asks for nothing more.
    assert_eq!(
        motions.place("side", at_left(8.0), 200.0, start + ms(210), false),
        (at_left(8.0), false)
    );
    assert_eq!(motions.moving("side"), Some(false));
    assert_eq!(
        motions.place("side", at_left(8.0), 200.0, start + ms(400), false),
        (at_left(8.0), false)
    );
}

#[test]
fn opacity_moves_with_the_offsets() {
    let motions = Motions::default();
    let start = Instant::now();
    let hidden = Place {
        opacity: 0.0,
        ..at_left(-300.0)
    };
    motions.place("side", hidden, 100.0, start, false);
    let (half, _) = motions.place("side", at_left(8.0), 100.0, start + ms(50), false);
    // The motion starts at the frame that sees the change.
    assert_eq!(half.opacity, 0.0);
    let (later, _) = motions.place("side", at_left(8.0), 100.0, start + ms(100), false);
    assert!((later.opacity - 0.875).abs() < 1e-3, "{}", later.opacity);
}

#[test]
fn a_change_midway_turns_from_where_it_is_drawn_over_the_new_duration() {
    let motions = Motions::default();
    let start = Instant::now();
    motions.place("side", at_left(-300.0), 180.0, start, false);
    motions.place("side", at_left(8.0), 180.0, start, false);
    let (drawn, _) = motions.place("side", at_left(8.0), 180.0, start + ms(90), false);
    let (turned, moving) = motions.place("side", at_left(-300.0), 140.0, start + ms(90), false);
    assert!(moving);
    assert_eq!(turned, drawn, "no jump as it turns");
    let (back, moving) = motions.place("side", at_left(-300.0), 140.0, start + ms(231), false);
    assert!(!moving, "the new duration, 140ms, counts from the turn");
    assert_eq!(back, at_left(-300.0));
}

#[test]
fn reduce_motion_and_checks_jump_to_the_end() {
    let motions = Motions::default();
    let now = Instant::now();
    motions.place("side", at_left(-300.0), 180.0, now, true);
    assert_eq!(
        motions.place("side", at_left(8.0), 180.0, now, true),
        (at_left(8.0), false)
    );
}

#[test]
fn an_offset_that_comes_or_goes_jumps() {
    let motions = Motions::default();
    let start = Instant::now();
    motions.place("side", at_left(-300.0), 200.0, start, false);
    let anchored_right = Place {
        left: None,
        right: Some(8.0),
        ..at_left(0.0)
    };
    let (drawn, _) = motions.place("side", anchored_right, 200.0, start + ms(1), false);
    assert_eq!(drawn.left, None);
    assert_eq!(drawn.right, Some(8.0));
}

#[test]
fn views_that_leave_are_forgotten() {
    let motions = Motions::default();
    let now = Instant::now();
    motions.place("side", at_left(0.0), 180.0, now, false);
    motions.place("gone", at_left(0.0), 180.0, now, false);
    let tree = parse_tree(
        r#"{"type":"view","props":{"id":"root"},"children":[{"type":"view","props":{"id":"side","transitionMs":180}}]}"#,
    )
    .expect("a valid tree");
    motions.sync(&tree);
    assert!(motions.moving("side").is_some());
    assert!(motions.moving("gone").is_none());
}

/// A glass panel at `left` in a 400×200 window, moving over a second: long
/// enough that a busy machine still draws it midway.
fn panel(left: f32) -> crate::tree::NodeSpec {
    parse_tree(&format!(
        r##"{{"type":"view","props":{{"id":"1","fill":true,"relative":true}},"children":[
  {{"type":"view","props":{{"id":"side","absolute":true,"top":8,"left":{left},"width":100,"height":50,
    "background":"#6e56cf","material":"thin","transitionMs":1000}}}}]}}"##
    ))
    .expect("the panel parses")
}

#[sumi::test]
fn the_laid_out_place_follows_the_drawn_one(cx: &mut TestAppContext) {
    // Reduce Motion (another test turns it on) would jump it to its end.
    let _reduce = crate::pulse::REDUCE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (tx, _rx) = mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let map = layout.clone();
    let (view, cx) = cx.add_window_view(|_, cx| {
        RootView::new(Document::new(panel(-120.0)), false, events, layout, cx)
    });
    cx.simulate_resize(size(px(400.0), px(200.0)));
    // Each frame's glass panes' left edges: the pane is the view as drawn.
    let draw = |cx: &mut sumi::VisualTestContext| {
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            window
                .last_glass_drawn()
                .iter()
                .map(|pane| f32::from(pane.shape.origin.x))
                .collect::<Vec<_>>()
        })
    };
    let left = |map: &LayoutMap| f32::from(map.bounds("side").expect("laid out").origin.x);
    let panes = draw(cx);
    assert_eq!(left(&map), -120.0, "it appears where it stands");
    assert!(panes.is_empty(), "outside the window: no pane");
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_tree(panel(8.0), cx)));
    let _ = draw(cx);
    // The frame that sees the change draws it where it was: the motion starts there.
    assert!(left(&map) < -100.0, "{}", left(&map));
    // Midway, the pane is where the view is drawn, not where it is going.
    // A fifth of the way in time, past half of the way: inside the window.
    std::thread::sleep(ms(200));
    let panes = draw(cx);
    let midway = left(&map);
    assert!(midway > -120.0 && midway < 8.0, "{midway}");
    assert_eq!(panes, vec![midway]);
    std::thread::sleep(ms(850));
    let panes = draw(cx);
    assert_eq!(left(&map), 8.0, "arrived");
    assert_eq!(panes, vec![8.0]);
}
