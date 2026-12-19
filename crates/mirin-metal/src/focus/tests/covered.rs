//! Keyboard ownership when a menu or another trap covers a selected field.

use super::{command, focus, focused, new_tree, open, parse_tree};
use sumi::TestAppContext;

const BODY: &str = r#"{"type":"input","props":{"id":"body","value":"one two three",
    "selection":{"start":4,"end":7},"onSelection":true}}"#;
const KEYS: &str = r#"{"type":"view","props":{"id":"keys","onWindowKey":true}}"#;
const MENU: &str = r#"{"type":"view","props":{"id":"menu","focusTrap":true},
    "children":[{"type":"view","props":{"id":"copy","focusable":true}}]}"#;

fn page(field: &str, overlay: &str) -> String {
    format!(
        r#"{{"type":"view","props":{{"id":"root","fill":true}},"children":[{field},{overlay}]}}"#
    )
}

#[sumi::test]
fn an_overlay_returns_focus_to_the_field_when_the_keys_view_reappears(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, &page(BODY, KEYS));
    command(&view, cx, focus("body", None));
    new_tree(&view, cx, parse_tree(&page(BODY, MENU)).unwrap());
    assert_eq!(focused(&view, cx), None);
    // Inspect the painted field, including when a sheet replaces the menu.
    for overlay in [MENU.to_owned(), MENU.replace("menu", "sheet")] {
        new_tree(&view, cx, parse_tree(&page(BODY, &overlay)).unwrap());
        cx.update(|_, cx| {
            let field = &view.read(cx).inputs["body"];
            let drawn = field.selection.drawn.borrow();
            let display = &drawn.as_ref().expect("painted input").display;
            assert_eq!(display.selection, Some(4..7));
            assert_eq!(display.caret, None);
        });
    }
    new_tree(&view, cx, parse_tree(&page(BODY, KEYS)).unwrap());
    assert_eq!(focused(&view, cx).as_deref(), Some("body"));
    cx.simulate_keystrokes("x");
    cx.update(|_, cx| assert_eq!(view.read(cx).inputs["body"].field.buffer, "one x three"));
}

#[sumi::test]
fn a_field_without_focus_does_not_claim_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, &page(BODY, KEYS));
    new_tree(&view, cx, parse_tree(&page(BODY, MENU)).unwrap());
    new_tree(&view, cx, parse_tree(&page(BODY, KEYS)).unwrap());
    assert_eq!(focused(&view, cx), None);
}

#[sumi::test]
fn an_autofocus_request_on_close_takes_precedence(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, &page(BODY, KEYS));
    command(&view, cx, focus("body", None));
    new_tree(&view, cx, parse_tree(&page(BODY, MENU)).unwrap());
    let search = r#"{"type":"input","props":{"id":"search","autofocus":true,"value":""}}"#;
    new_tree(&view, cx, parse_tree(&page(BODY, search)).unwrap());
    assert_eq!(focused(&view, cx).as_deref(), Some("search"));
    new_tree(&view, cx, parse_tree(&page(BODY, KEYS)).unwrap());
    assert_eq!(focused(&view, cx), None);
}

#[sumi::test]
fn reusing_a_removed_fields_id_does_not_restore_focus(cx: &mut TestAppContext) {
    let (view, cx, _rx) = open(cx, &page(BODY, KEYS));
    command(&view, cx, focus("body", None));
    new_tree(&view, cx, parse_tree(&page(BODY, MENU)).unwrap());
    new_tree(&view, cx, parse_tree(&page(KEYS, MENU)).unwrap());
    new_tree(&view, cx, parse_tree(&page(BODY, KEYS)).unwrap());
    assert_eq!(focused(&view, cx), None);
}
