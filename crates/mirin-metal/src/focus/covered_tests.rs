//! A field a menu opened over (`state.rs`): a right press on its
//! selected words leaves them selected, they stay drawn while the menu has
//! the keyboard, and the field has the keyboard back when the menu goes,
//! though a window-key view appeared with it (Dashi's KeySink); a menu that
//! gives way to a sheet leaves the field covered until the sheet goes.

use sumi::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

use super::tests::{command, draw, heard, open};
use super::FocusCommand;
use crate::events::EventKind;
use crate::tree::parse_tree;
use crate::window::RootView;

const PAGE: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"body","value":"one two three","multiline":true,"height":80,
    "selection":{"start":4,"end":7},"onSelection":true,"onContextMenu":true}},
  {"type":"view","props":{"id":"keys","onWindowKey":true}}]}"##;

/// The page with a menu over it: a trap with a row, its own window keys, and no KeySink.
const MENU: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"body","value":"one two three","multiline":true,"height":80,
    "selection":{"start":4,"end":7},"onSelection":true,"onContextMenu":true}},
  {"type":"view","props":{"id":"menu","focusTrap":true,"occlude":true},"children":[
    {"type":"view","props":{"id":"menu-keys","onWindowKey":true}},
    {"type":"view","props":{"id":"copy","focusable":true,"onPress":true,"height":20}}]}]}"##;

/// The page as the menu closed: the KeySink is back, a new one.
const CLOSED: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"body","value":"one two three","multiline":true,"height":80,
    "selection":{"start":4,"end":7},"onSelection":true,"onContextMenu":true}},
  {"type":"view","props":{"id":"keys-again","onWindowKey":true}}]}"##;

/// A sheet in the menu's place, with no field of its own.
const SHEET: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"body","value":"one two three","multiline":true,"height":80,
    "selection":{"start":4,"end":7},"onSelection":true,"onContextMenu":true}},
  {"type":"view","props":{"id":"sheet","focusTrap":true,"occlude":true},"children":[
    {"type":"view","props":{"id":"ok","focusable":true,"onPress":true,"height":20}}]}]}"##;

fn show(view: &sumi::Entity<RootView>, cx: &mut VisualTestContext, json: &str) {
    let tree = parse_tree(json).expect("the tree parses");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.set_tree(tree, cx));
        view.update(cx, |view, cx| view.apply_pending_focus(window, cx));
    });
    draw(cx);
}

/// Whether the body has the keyboard, whether it is covered, and the selection it draws.
fn body(
    view: &sumi::Entity<RootView>,
    cx: &mut VisualTestContext,
) -> (bool, bool, Option<std::ops::Range<usize>>) {
    cx.update(|window, cx| {
        let view = view.read(cx);
        let state = &view.inputs["body"];
        let focused = state.focus.is_focused(window);
        let covered = view.focus.covered("body");
        let drawn = state
            .field
            .display_with_selection(focused, focused || covered, false)
            .selection;
        (focused, covered, drawn)
    })
}

fn focus_body(view: &sumi::Entity<RootView>, cx: &mut VisualTestContext) {
    command(
        view,
        cx,
        FocusCommand::Focus {
            id: "body".into(),
            visible: Some(false),
        },
    );
}

#[sumi::test]
fn a_menu_over_selected_words_keeps_them_and_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, PAGE);
    focus_body(&view, cx);
    assert_eq!(body(&view, cx), (true, false, Some(4..7)));
    heard(&rx);
    // A right press on "two": the menu is asked for, and nothing moves.
    let bounds = cx
        .update(|_, cx| view.read(cx).layout.node("body"))
        .expect("the field was painted");
    let at = sumi::point(
        sumi::px(bounds.x + 2.0),
        sumi::px(bounds.y + bounds.height / 2.0),
    );
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    draw(cx);
    let events = heard(&rx);
    assert!(events
        .iter()
        .any(|(id, kind)| id == "body" && matches!(kind, EventKind::ContextMenu { .. })));
    assert!(events
        .iter()
        .all(|(_, kind)| !matches!(kind, EventKind::Selection { .. })));
    assert_eq!(body(&view, cx), (true, false, Some(4..7)));
    // The menu takes the keyboard; the words stay selected and drawn.
    show(&view, cx, MENU);
    assert_eq!(body(&view, cx), (false, true, Some(4..7)));
    // It closes and the KeySink comes back: the field has the keyboard again.
    show(&view, cx, CLOSED);
    assert_eq!(body(&view, cx), (true, false, Some(4..7)));
}

#[sumi::test]
fn a_sheet_in_the_menus_place_keeps_the_field_covered_until_it_goes(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, PAGE);
    focus_body(&view, cx);
    show(&view, cx, MENU);
    show(&view, cx, SHEET);
    assert_eq!(body(&view, cx), (false, true, Some(4..7)));
    show(&view, cx, CLOSED);
    assert_eq!(body(&view, cx), (true, false, Some(4..7)));
}

#[sumi::test]
fn a_field_without_the_keyboard_is_not_covered(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, PAGE);
    show(&view, cx, MENU);
    assert_eq!(body(&view, cx), (false, false, None));
    show(&view, cx, CLOSED);
    assert_eq!(body(&view, cx), (false, false, None));
}
