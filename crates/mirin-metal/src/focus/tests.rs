//! The focus model driven through the host's own `RootView` on sumi's test
//! platform: the driver's focus and blur, the events a listening field or
//! view hears, Home and End in a group, and where Escape goes.

use std::sync::mpsc::{self, Receiver};

use sumi::{point, px, size, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext};

mod covered;

use super::FocusCommand;
use crate::events::{EventKind, EventSender, NativeUiEvent};
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

const FORM: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"name","value":"","onKey":true,"onFocusChange":true}},
  {"type":"view","props":{"id":"menu","focusGroup":true,"selectsOnFocus":true},"children":[
    {"type":"view","props":{"id":"a","focusable":true,"onPress":true,"onFocusChange":true}},
    {"type":"view","props":{"id":"b","focusable":true,"onPress":true}},
    {"type":"view","props":{"id":"c","focusable":true,"onPress":true}}]},
  {"type":"view","props":{"id":"keys","onWindowKey":true}}]}"##;

pub(super) fn open<'a>(
    cx: &'a mut TestAppContext,
    json: &str,
) -> (
    Entity<RootView>,
    &'a mut VisualTestContext,
    Receiver<NativeUiEvent>,
) {
    let tree = parse_tree(json).expect("the tree parses");
    let (tx, rx) = mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, events, layout, cx)
    });
    cx.simulate_resize(size(px(400.0), px(300.0)));
    draw(cx);
    (view, cx, rx)
}

pub(super) fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

pub(super) fn command(view: &Entity<RootView>, cx: &mut VisualTestContext, command: FocusCommand) {
    cx.update(|window, cx| view.update(cx, |view, cx| view.focus_command(command, window, cx)));
    draw(cx);
}

fn focus(id: &str, visible: Option<bool>) -> FocusCommand {
    FocusCommand::Focus {
        id: id.to_owned(),
        visible,
    }
}

fn focused(view: &Entity<RootView>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, cx| view.read(cx).focused_stop(window))
}

/// The events sent since the last look, but the window's own (`frame`, `active`…).
pub(super) fn heard(rx: &Receiver<NativeUiEvent>) -> Vec<(String, EventKind)> {
    rx.try_iter()
        .filter(|event| event.node_id != "root")
        .map(|event| (event.node_id, event.kind))
        .collect()
}

fn focus_event(id: &str, focused: bool, visible: bool) -> (String, EventKind) {
    (id.to_owned(), EventKind::Focus { focused, visible })
}

#[sumi::test]
fn the_driver_moves_the_keyboard_and_a_listener_hears_it(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, FORM);
    heard(&rx);
    // Nothing moved focus yet: no ring unless asked for.
    command(&view, cx, focus("a", None));
    assert_eq!(focused(&view, cx).as_deref(), Some("a"));
    assert_eq!(heard(&rx), [focus_event("a", true, false)]);
    // The same view, now as if the keyboard had moved there: only the ring changes.
    command(&view, cx, focus("a", Some(true)));
    assert_eq!(heard(&rx), [focus_event("a", true, true)]);
    // A blur of a view that hasn't the keyboard does nothing.
    command(&view, cx, FocusCommand::Blur { id: "b".into() });
    assert_eq!(focused(&view, cx).as_deref(), Some("a"));
    assert!(heard(&rx).is_empty());
    // To a field: the view hears it let go; `b` doesn't listen.
    command(&view, cx, focus("name", None));
    assert_eq!(focused(&view, cx).as_deref(), Some("name"));
    assert_eq!(
        heard(&rx),
        [
            focus_event("a", false, false),
            focus_event("name", true, true)
        ]
    );
    command(&view, cx, FocusCommand::Blur { id: "name".into() });
    assert_eq!(focused(&view, cx), None);
    assert_eq!(heard(&rx), [focus_event("name", false, false)]);
    // A node that takes no keyboard is left alone.
    command(&view, cx, focus("keys", Some(true)));
    assert_eq!(focused(&view, cx), None);
    assert!(heard(&rx).is_empty());
}

#[sumi::test]
fn home_and_end_go_to_the_ends_of_a_group_and_press_what_they_reach(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, FORM);
    command(&view, cx, focus("b", Some(true)));
    heard(&rx);
    cx.simulate_keystrokes("end");
    draw(cx);
    assert_eq!(focused(&view, cx).as_deref(), Some("c"));
    assert_eq!(
        heard(&rx),
        [("c".to_owned(), EventKind::Press(Default::default()))]
    );
    // At the end already: nothing moves, nothing is pressed again.
    cx.simulate_keystrokes("end");
    draw(cx);
    assert!(heard(&rx).is_empty());
    cx.simulate_keystrokes("home");
    draw(cx);
    assert_eq!(focused(&view, cx).as_deref(), Some("a"));
    assert_eq!(
        heard(&rx),
        [
            ("a".to_owned(), EventKind::Press(Default::default())),
            focus_event("a", true, true)
        ]
    );
}

#[sumi::test]
fn escape_in_a_field_is_its_key(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, FORM);
    command(&view, cx, focus("name", Some(true)));
    heard(&rx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(
        heard(&rx),
        [(
            "name".to_owned(),
            EventKind::Key {
                value: "Escape".into()
            }
        )]
    );
}

/// The key a `windowkey` event names, from what was heard.
fn window_keys(heard: &[(String, EventKind)]) -> Vec<(String, String)> {
    heard
        .iter()
        .filter_map(|(id, kind)| match kind {
            EventKind::WindowKey { key, .. } => Some((id.clone(), key.key.clone())),
            _ => None,
        })
        .collect()
}

#[sumi::test]
fn escape_on_a_focused_view_goes_to_the_last_window_key_view(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, FORM);
    command(&view, cx, focus("b", Some(true)));
    heard(&rx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(
        window_keys(&heard(&rx)),
        [("keys".to_owned(), "escape".to_owned())]
    );
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("b"),
        "the view keeps the keyboard"
    );
}

#[sumi::test]
fn escape_in_a_dialog_goes_to_its_window_key_view(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(
        cx,
        r##"{"type":"view","props":{"id":"root","fill":true},"children":[
          {"type":"view","props":{"id":"behind","focusable":true}},
          {"type":"view","props":{"id":"page-keys","onWindowKey":true}},
          {"type":"view","props":{"id":"dialog","focusTrap":true,"access":{"role":"dialog"}},"children":[
            {"type":"view","props":{"id":"ok","focusable":true,"onPress":true}},
            {"type":"view","props":{"id":"dialog-keys","onWindowKey":true}}]}]}"##,
    );
    // The trap: the driver can't move the keyboard behind it.
    command(&view, cx, focus("behind", Some(true)));
    assert_eq!(focused(&view, cx), None);
    command(&view, cx, focus("ok", Some(true)));
    heard(&rx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(
        window_keys(&heard(&rx)),
        [("dialog-keys".to_owned(), "escape".to_owned())]
    );
    // With nothing focused, the same.
    command(&view, cx, FocusCommand::Blur { id: "ok".into() });
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(
        window_keys(&heard(&rx)),
        [("dialog-keys".to_owned(), "escape".to_owned())]
    );
}

const PRESSES: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"name","value":"","height":40,"onFocusChange":true}},
  {"type":"view","props":{"id":"elsewhere","height":40,"onPress":true}},
  {"type":"view","props":{"id":"list","keepsFocus":true},"children":[
    {"type":"view","props":{"id":"option","height":40,"onPress":true}}]},
  {"type":"view","props":{"id":"panel","height":40,"onHover":true}}]}"##;

fn centre(view: &Entity<RootView>, cx: &mut VisualTestContext, id: &str) -> Point<Pixels> {
    let bounds = cx
        .update(|_, cx| view.read(cx).layout.node(id))
        .expect("the node was painted");
    point(
        px(bounds.x + bounds.width / 2.0),
        px(bounds.y + bounds.height / 2.0),
    )
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

#[sumi::test]
fn a_press_outside_the_focused_field_lets_its_keyboard_go(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, PRESSES);
    let field = centre(&view, cx, "name");
    press(cx, field);
    assert_eq!(focused(&view, cx).as_deref(), Some("name"));
    assert_eq!(heard(&rx), [focus_event("name", true, false)]);
    // Pressed again, it keeps it: nothing is heard.
    press(cx, field);
    assert_eq!(focused(&view, cx).as_deref(), Some("name"));
    assert!(heard(&rx)
        .iter()
        .all(|(_, kind)| !matches!(kind, EventKind::Focus { .. })));
    // Inside a `keepsFocus` view (a combobox's list) it stays too.
    let option = centre(&view, cx, "option");
    press(cx, option);
    assert_eq!(focused(&view, cx).as_deref(), Some("name"));
    assert!(heard(&rx)
        .iter()
        .all(|(_, kind)| !matches!(kind, EventKind::Focus { .. })));
    // Anywhere else the window takes it: the field hears it go, and its
    // focus border and caret go with it (the field draws them while it has it).
    let elsewhere = centre(&view, cx, "elsewhere");
    press(cx, elsewhere);
    assert_eq!(focused(&view, cx), None);
    let focus: Vec<_> = heard(&rx)
        .into_iter()
        .filter(|(_, kind)| matches!(kind, EventKind::Focus { .. }))
        .collect();
    assert_eq!(focus, [focus_event("name", false, false)]);
}

#[sumi::test]
fn typing_is_not_the_pointer_leaving(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, PRESSES);
    let field = centre(&view, cx, "name");
    press(cx, field);
    let panel = centre(&view, cx, "panel");
    cx.simulate_mouse_move(panel, None, Modifiers::default());
    draw(cx);
    let hovers = |rx: &Receiver<NativeUiEvent>| -> Vec<bool> {
        heard(rx)
            .into_iter()
            .filter_map(|(id, kind)| match kind {
                EventKind::Hover { hovered } if id == "panel" => Some(hovered),
                _ => None,
            })
            .collect()
    };
    assert_eq!(hovers(&rx), [true]);
    // Keys go to the field while the pointer rests on the panel: it stays hovered.
    cx.simulate_keystrokes("a b c");
    draw(cx);
    assert!(hovers(&rx).is_empty());
    // The pointer leaving it is.
    cx.simulate_mouse_move(field, None, Modifiers::default());
    draw(cx);
    assert_eq!(hovers(&rx), [false]);
}

/// Two pages side by side, and a field: the driver moves the keyboard
/// between the embeds as a press would, and back to the window.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const PANES: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"name","value":""}},
  {"type":"embed","props":{"id":"left","socket":"/nonexistent/mirin-test-left","width":100,"height":100}},
  {"type":"embed","props":{"id":"right","socket":"/nonexistent/mirin-test-right","width":100,"height":100}}]}"##;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn embed_with_keys(view: &Entity<RootView>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, cx| view.read(cx).embeds.focused(window).map(str::to_owned))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[sumi::test]
fn the_driver_gives_an_embed_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, PANES);
    command(&view, cx, focus("left", None));
    assert_eq!(embed_with_keys(&view, cx).as_deref(), Some("left"));
    assert_eq!(focused(&view, cx), None);
    command(&view, cx, focus("right", Some(true)));
    assert_eq!(embed_with_keys(&view, cx).as_deref(), Some("right"));
    // A blur of the embed without the keyboard does nothing.
    command(&view, cx, FocusCommand::Blur { id: "left".into() });
    assert_eq!(embed_with_keys(&view, cx).as_deref(), Some("right"));
    command(&view, cx, FocusCommand::Blur { id: "right".into() });
    assert_eq!(embed_with_keys(&view, cx), None);
    // From a field to an embed, and an embed to a field.
    command(&view, cx, focus("name", None));
    command(&view, cx, focus("left", None));
    assert_eq!(embed_with_keys(&view, cx).as_deref(), Some("left"));
    assert_eq!(focused(&view, cx), None);
    command(&view, cx, focus("name", None));
    assert_eq!(embed_with_keys(&view, cx), None);
    assert_eq!(focused(&view, cx).as_deref(), Some("name"));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn told_focused(view: &Entity<RootView>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        view.read(cx)
            .embeds
            .told_focused()
            .into_iter()
            .map(str::to_owned)
            .collect()
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[sumi::test]
fn an_embed_is_told_when_a_field_takes_its_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, PANES);
    command(&view, cx, focus("left", None));
    assert_eq!(told_focused(&view, cx), ["left"]);
    command(&view, cx, focus("right", None));
    assert_eq!(told_focused(&view, cx), ["right"]);
    // The driver gives a field the keyboard: the page hears it lost it.
    command(&view, cx, focus("name", Some(true)));
    assert_eq!(focused(&view, cx).as_deref(), Some("name"));
    assert!(told_focused(&view, cx).is_empty());
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[sumi::test]
fn an_embed_behind_a_trap_keeps_no_keyboard(cx: &mut TestAppContext) {
    let tree = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
      {"type":"embed","props":{"id":"page","socket":"/nonexistent/mirin-test-page","width":100,"height":100}},
      {"type":"view","props":{"id":"sheet","focusTrap":true},"children":[
        {"type":"view","props":{"id":"ok","focusable":true,"onPress":true}}]}]}"##;
    let (view, cx, _rx) = open(cx, tree);
    command(&view, cx, focus("page", None));
    assert_eq!(embed_with_keys(&view, cx), None);
}

/// A page under its tab's name, which the driver draws again each time the
/// page renames itself (a chat's unread count in its title).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn titled(title: &str) -> crate::tree::NodeSpec {
    parse_tree(&format!(
        r##"{{"type":"view","props":{{"id":"root","fill":true}},"children":[
      {{"type":"text","props":{{}},"children":["{title}"]}},
      {{"type":"input","props":{{"id":"name","value":""}}}},
      {{"type":"embed","props":{{"id":"page","socket":"/nonexistent/mirin-test-page","width":100,"height":100}}}}]}}"##
    ))
    .expect("the tree parses")
}

/// A new tree from the driver, applied as its loop applies one (`drive.rs`).
fn new_tree(view: &Entity<RootView>, cx: &mut VisualTestContext, tree: crate::tree::NodeSpec) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.set_tree(tree, cx);
            view.apply_pending_focus(window, cx);
        })
    });
    draw(cx);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[sumi::test]
fn an_embed_keeps_the_keyboard_when_the_tree_changes_around_it(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, r##"{"type":"view","props":{"id":"root","fill":true}}"##);
    new_tree(&view, cx, titled("Inbox"));
    command(&view, cx, focus("page", None));
    assert_eq!(embed_with_keys(&view, cx).as_deref(), Some("page"));
    // The page renames itself as it is typed into: its keys stay its own.
    for unread in 1..=3 {
        new_tree(&view, cx, titled(&format!("({unread}) Inbox")));
        assert_eq!(embed_with_keys(&view, cx).as_deref(), Some("page"));
        assert_eq!(told_focused(&view, cx), ["page"]);
    }
    // A field the driver gives the keyboard still takes it.
    command(&view, cx, focus("name", None));
    assert_eq!(embed_with_keys(&view, cx), None);
    assert_eq!(focused(&view, cx).as_deref(), Some("name"));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[sumi::test]
fn a_trap_appearing_still_takes_the_keyboard_from_an_embed(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, r##"{"type":"view","props":{"id":"root","fill":true}}"##);
    new_tree(&view, cx, titled("Inbox"));
    command(&view, cx, focus("page", None));
    assert_eq!(embed_with_keys(&view, cx).as_deref(), Some("page"));
    // A sheet with its trap opens over the page: the window takes the keyboard.
    let sheet = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
      {"type":"embed","props":{"id":"page","socket":"/nonexistent/mirin-test-page","width":100,"height":100}},
      {"type":"view","props":{"id":"sheet","focusTrap":true},"children":[
        {"type":"view","props":{"id":"ok","focusable":true,"onPress":true}}]}]}"##;
    new_tree(&view, cx, parse_tree(sheet).expect("the tree parses"));
    assert_eq!(embed_with_keys(&view, cx), None);
}
