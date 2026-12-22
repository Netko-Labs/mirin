//! A menu's presses through a painted window (`press.rs`): rows chosen by
//! letting the button go over them (`pressOnRelease`), and an outside that
//! hands a right press on to what is under it once it has gone
//! (`passRightPress`). Pixel positions are the window's.

use std::sync::mpsc::{channel, Receiver};

use sumi::{point, px, size, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::events::{EventKind, EventSender, NativeUiEvent};
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

/// A page (with its own menu) filling 400 × 300, and over it what `over` adds.
fn tree(over: serde_json::Value) -> crate::tree::NodeSpec {
    let json = serde_json::json!({
        "type": "view", "props": { "id": "root", "fill": true },
        "children": [
            { "type": "view", "props": { "id": "page", "fill": true, "onContextMenu": true } },
            over,
        ]
    });
    parse_tree(&json.to_string()).expect("a menu's tree")
}

/// A menu at (100, 100), two rows of 30 that choose on release.
fn menu() -> serde_json::Value {
    let row = |id: &str, top: f32| {
        serde_json::json!({
            "type": "view",
            "props": { "id": id, "absolute": true, "left": 0, "top": top, "width": 120, "height": 30,
                       "onPress": true, "pressOnRelease": true }
        })
    };
    serde_json::json!({
        "type": "view",
        "props": { "id": "menu", "absolute": true, "left": 100, "top": 100, "width": 120, "height": 60, "occlude": true },
        "children": [row("first", 0.0), row("second", 30.0)]
    })
}

/// The outside of an open menu: it closes on a right press and passes it on.
fn outside() -> serde_json::Value {
    serde_json::json!({
        "type": "view",
        "props": { "id": "outside", "absolute": true, "left": 0, "top": 0, "right": 0, "bottom": 0,
                   "occlude": true, "onContextMenu": true, "passRightPress": true }
    })
}

fn open(
    cx: &mut TestAppContext,
    over: serde_json::Value,
) -> (Receiver<NativeUiEvent>, &mut VisualTestContext) {
    let tree = tree(over);
    let (tx, events) = channel();
    let layout = LayoutMap::default();
    let sender = EventSender::new(tx, layout.clone());
    let (_, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, sender, layout, cx)
    });
    cx.simulate_resize(size(px(400.0), px(300.0)));
    draw(cx);
    (events, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// A new tree comes, with `over` over the page, as the driver's does
/// (`drive.rs`): whether a press waiting on the outside was passed on.
fn new_tree(cx: &mut VisualTestContext, over: serde_json::Value) -> bool {
    let next = tree(over);
    let passed = cx.update(|window, cx| {
        let view = window.root::<RootView>().flatten().expect("the root view");
        view.update(cx, |view, cx| {
            view.tree.replace(next);
            cx.notify();
            view.take_passed()
        })
    });
    let sent = passed.is_some();
    if let Some(passed) = passed {
        cx.update(|window, cx| crate::pointer::pass_on(passed, window, cx));
    }
    sent
}

/// Presses and menus asked for, by node.
fn heard(events: &Receiver<NativeUiEvent>) -> Vec<(String, &'static str)> {
    events
        .try_iter()
        .filter_map(|event| match event.kind {
            EventKind::Press(_) => Some((event.node_id, "press")),
            EventKind::ContextMenu { .. } => Some((event.node_id, "menu")),
            _ => None,
        })
        .collect()
}

fn pressed(id: &str) -> (String, &'static str) {
    (id.to_string(), "press")
}

fn menu_of(id: &str) -> (String, &'static str) {
    (id.to_string(), "menu")
}

#[sumi::test]
fn holding_the_right_button_onto_a_row_and_letting_go_chooses_it(cx: &mut TestAppContext) {
    let (events, cx) = open(cx, menu());
    let none = Modifiers::default();
    // Pressed on the page, beside the menu, moved onto its second row.
    cx.simulate_mouse_down(point(px(60.0), px(60.0)), MouseButton::Right, none);
    cx.simulate_mouse_move(point(px(150.0), px(145.0)), MouseButton::Right, none);
    cx.simulate_mouse_up(point(px(150.0), px(145.0)), MouseButton::Right, none);
    assert_eq!(heard(&events), [menu_of("page"), pressed("second")]);
}

#[sumi::test]
fn a_plain_click_that_opens_a_menu_under_the_pointer_chooses_nothing(cx: &mut TestAppContext) {
    let (events, cx) = open(cx, menu());
    let none = Modifiers::default();
    // Down and up where it began (the menu opened there) or hardly moved.
    cx.simulate_mouse_down(point(px(110.0), px(110.0)), MouseButton::Right, none);
    cx.simulate_mouse_up(point(px(110.0), px(110.0)), MouseButton::Right, none);
    cx.simulate_mouse_down(point(px(110.0), px(110.0)), MouseButton::Right, none);
    cx.simulate_mouse_move(point(px(114.0), px(113.0)), MouseButton::Right, none);
    cx.simulate_mouse_up(point(px(114.0), px(113.0)), MouseButton::Right, none);
    assert!(heard(&events).is_empty());
}

#[sumi::test]
fn a_button_inside_nested_drag_regions_keeps_its_press(cx: &mut TestAppContext) {
    let region = |id: &str, content| {
        serde_json::json!({
            "type": "view",
            "props": { "id": id, "dragRegion": true, "absolute": true, "left": 0, "top": 0,
                       "width": 200, "height": 40 },
            "children": [content]
        })
    };
    let button = serde_json::json!({
        "type": "view", "props": { "id": "back", "onPress": true, "width": 28, "height": 28 }
    });
    let (events, cx) = open(cx, region("sidebar", region("row", button)));
    let at = point(px(14.), px(14.));
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    assert_eq!(heard(&events), [pressed("back")]);
}

#[sumi::test]
fn a_left_click_on_a_row_presses_it_once(cx: &mut TestAppContext) {
    let (events, cx) = open(cx, menu());
    let none = Modifiers::default();
    // Its own click, moved within it past the travel: once, not twice.
    cx.simulate_mouse_down(point(px(105.0), px(110.0)), MouseButton::Left, none);
    cx.simulate_mouse_move(point(px(180.0), px(112.0)), MouseButton::Left, none);
    cx.simulate_mouse_up(point(px(180.0), px(112.0)), MouseButton::Left, none);
    assert_eq!(heard(&events), [pressed("first")]);
    // Down on one row, let go on the other: the other.
    cx.simulate_mouse_down(point(px(110.0), px(110.0)), MouseButton::Left, none);
    cx.simulate_mouse_move(point(px(110.0), px(145.0)), MouseButton::Left, none);
    cx.simulate_mouse_up(point(px(110.0), px(145.0)), MouseButton::Left, none);
    assert_eq!(heard(&events), [pressed("second")]);
}

#[sumi::test]
fn an_outside_passes_its_right_press_on_once_it_has_gone(cx: &mut TestAppContext) {
    let (events, cx) = open(cx, outside());
    let none = Modifiers::default();
    let at = point(px(60.0), px(70.0));
    cx.simulate_mouse_down(at, MouseButton::Right, none);
    cx.simulate_mouse_up(at, MouseButton::Right, none);
    // The outside heard it, the page under it not yet.
    assert_eq!(heard(&events), [menu_of("outside")]);
    // A tree that still has it passes nothing on.
    assert!(!new_tree(cx, outside()));
    assert!(heard(&events).is_empty());
    // The app closes it: the tree without it is drawn at once, and the
    // press goes on to the page under it, where it was made.
    assert!(new_tree(
        cx,
        serde_json::json!({ "type": "view", "props": { "id": "nothing" } })
    ));
    assert_eq!(heard(&events), [menu_of("page")]);
    // Once: the next tree passes nothing again.
    assert!(!new_tree(cx, outside()));
    assert!(heard(&events).is_empty());
}

#[sumi::test]
fn a_press_the_outside_kept_is_dropped(cx: &mut TestAppContext) {
    let (events, cx) = open(cx, outside());
    let none = Modifiers::default();
    cx.simulate_mouse_down(point(px(60.0), px(70.0)), MouseButton::Right, none);
    assert_eq!(heard(&events), [menu_of("outside")]);
    // A newer press is the person's: the first is not passed on with it.
    cx.simulate_mouse_down(point(px(80.0), px(90.0)), MouseButton::Left, none);
    cx.simulate_mouse_up(point(px(80.0), px(90.0)), MouseButton::Left, none);
    assert!(!new_tree(
        cx,
        serde_json::json!({ "type": "view", "props": { "id": "nothing" } })
    ));
    assert!(heard(&events).is_empty());
}

#[sumi::test]
fn a_right_click_simulated_at_a_point_goes_to_the_innermost_menu_there(cx: &mut TestAppContext) {
    let (events, cx) = open(cx, menu());
    // Beside the menu, on the page: as the person's right click there (another surface passed it on).
    let command: crate::sim::SimCommand =
        serde_json::from_str(r#"{"kind":"contextmenu","x":60,"y":70}"#)
            .expect("a right click at a point");
    cx.update(|window, cx| {
        let root = window.root::<RootView>().flatten().expect("the root view");
        let (action, sender) = root.update(cx, |view, _| {
            (crate::sim::resolve(&command, view), view.events.clone())
        });
        let action = action.expect("a right click to make");
        crate::sim::perform(action, &sender, Some(&root), window, cx);
    });
    assert_eq!(heard(&events), [menu_of("page")]);
}

/// A field over the page, at its top left, 300 × 30, that takes right presses.
fn field() -> serde_json::Value {
    serde_json::json!({
        "type": "view",
        "props": { "id": "box", "absolute": true, "left": 0, "top": 0, "width": 300, "height": 30 },
        "children": [{
            "type": "input",
            "props": { "id": "field", "value": "hello world", "width": 300, "height": 30, "onContextMenu": true }
        }]
    })
}

/// The right presses heard, by node, with the offset each said.
fn menus(events: &Receiver<NativeUiEvent>) -> Vec<(String, Option<usize>)> {
    events
        .try_iter()
        .filter_map(|event| match event.kind {
            EventKind::ContextMenu { offset, .. } => Some((event.node_id, offset)),
            _ => None,
        })
        .collect()
}

#[sumi::test]
fn a_right_press_in_a_field_says_the_offset_under_it_and_the_page_stays_quiet(
    cx: &mut TestAppContext,
) {
    let (events, cx) = open(cx, field());
    let none = Modifiers::default();
    // Before the first letter, then past the last one.
    cx.simulate_mouse_down(point(px(1.0), px(15.0)), MouseButton::Right, none);
    cx.simulate_mouse_up(point(px(1.0), px(15.0)), MouseButton::Right, none);
    cx.simulate_mouse_down(point(px(290.0), px(15.0)), MouseButton::Right, none);
    cx.simulate_mouse_up(point(px(290.0), px(15.0)), MouseButton::Right, none);
    // Under the field, on the page.
    cx.simulate_mouse_down(point(px(200.0), px(200.0)), MouseButton::Right, none);
    cx.simulate_mouse_up(point(px(200.0), px(200.0)), MouseButton::Right, none);
    assert_eq!(
        menus(&events),
        [
            ("field".to_string(), Some(0)),
            ("field".to_string(), Some(11)),
            ("page".to_string(), None),
        ]
    );
}
