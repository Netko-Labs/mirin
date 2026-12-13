//! A field's text as a screen reader or an agent reads it (AT-SPI `Text`:
//! the words, the caret, the selection, the character count), and where
//! what they ask of it goes (`EditableText`: a whole value, a replaced
//! selection, a selection set in the field's runs).

use accesskit::{Action, ActionData, NodeId, Role, TextPosition, TextSelection};

use super::screen::{HeardText, Screen};
use crate::access::tree::{node_id, Request};

const FORM: &str = r##"{"type":"view","props":{"id":"1"},"children":[
    {"type":"input","props":{"id":"sum","value":"492","access":{"label":"Sum"}}},
    {"type":"input","props":{"id":"note","value":"buy milk\nand eggs","multiline":true}},
    {"type":"input","props":{"id":"search","value":"","placeholder":"Search","access":{"role":"search"}}},
    {"type":"input","props":{"id":"pw","value":"secret","secure":true,"placeholder":"Password"}}
]}"##;

fn heard(text: &str, caret: Option<usize>) -> HeardText {
    let count = text.chars().count();
    HeardText {
        text: text.to_owned(),
        count,
        caret,
        selection: caret.map(|caret| (caret, caret)),
    }
}

#[test]
fn every_field_reads_its_text() {
    let mut screen = Screen::new(FORM);
    screen.update();
    assert_eq!(screen.text(node_id("sum")), Some(heard("492", None)));
    assert_eq!(
        screen.text(node_id("note")),
        Some(heard("buy milk\nand eggs", None)),
        "a multiline field's lines, with their break"
    );
    assert_eq!(screen.text(node_id("search")), Some(heard("", None)));
    // A role that is not a field's (the search role) is still a field's
    // text: an empty field has a place for the caret.
    assert_eq!(
        screen.heard(node_id("search")).unwrap().role(),
        Role::SearchInput
    );
}

#[test]
fn a_password_says_how_long_it_is_and_never_what_it_is() {
    let mut screen = Screen::new(FORM);
    screen.update();
    let text = screen.text(node_id("pw")).unwrap();
    assert_eq!(text.count, 6, "filled, and how much");
    assert!(!text.text.contains("secret"));
    assert_eq!(text.text, "\u{2022}".repeat(6));
    // Typed into: still only its length.
    screen.focus(Some("pw"), Some("secret!"));
    screen.update();
    let text = screen.text(node_id("pw")).unwrap();
    assert_eq!((text.count, text.caret), (7, Some(7)));
    assert!(text.text.chars().all(|ch| ch == '\u{2022}'));
}

#[test]
fn the_focused_field_reads_what_is_typed_and_where_the_caret_is() {
    let mut screen = Screen::new(FORM);
    screen.update();
    screen.focus(Some("note"), Some("buy milk\nand eggs"));
    screen.select(9, 9);
    screen.update();
    assert_eq!(
        screen.text(node_id("note")),
        Some(heard("buy milk\nand eggs", Some(9))),
        "the caret at the second line's start"
    );
    // Dictation reads the words before the caret.
    let text = screen.text(node_id("note")).unwrap();
    let before: String = text.text.chars().take(text.caret.unwrap()).collect();
    assert_eq!(before, "buy milk\n");

    // Typing: the renderer's buffer, not the driver's lagging value.
    screen.focus(Some("note"), Some("buy milk\nand eggs, bread"));
    let took = screen.update();
    assert_eq!(
        screen.text(node_id("note")),
        Some(heard("buy milk\nand eggs, bread", Some(24)))
    );
    // The field and its second line alone: the first line is as it was.
    assert_eq!(took.sent, 2);

    // A selection, made backwards: the caret is where it moved to.
    screen.select(13, 9);
    let took = screen.update();
    let text = screen.text(node_id("note")).unwrap();
    assert_eq!((text.caret, text.selection), (Some(9), Some((9, 13))));
    assert_eq!(took.sent, 1, "only the field: its runs are as they were");

    // The keyboard leaves: the driver's value again, and no caret.
    screen.focus(None, None);
    screen.update();
    assert_eq!(
        screen.text(node_id("note")),
        Some(heard("buy milk\nand eggs", None))
    );
}

#[test]
fn lines_come_and_go_with_the_text() {
    let mut screen = Screen::new(FORM);
    screen.update();
    screen.focus(Some("note"), Some("one\ntwo\nthree\n"));
    screen.update();
    assert_eq!(
        screen.text(node_id("note")),
        Some(heard("one\ntwo\nthree\n", Some(14)))
    );
    let children = screen.heard(node_id("note")).unwrap().children().len();
    assert_eq!(children, 4, "three lines and the empty one after the break");
    screen.focus(Some("note"), Some("one"));
    screen.update();
    assert_eq!(screen.text(node_id("note")), Some(heard("one", Some(3))));
    assert_eq!(screen.heard(node_id("note")).unwrap().children().len(), 1);
}

#[test]
fn the_driver_writing_a_field_is_read_at_once() {
    let mut screen = Screen::new(FORM);
    screen.update();
    screen.patch(
        r#"{"op":"set","id":"sum","node":{"type":"input","props":{"id":"sum","value":"1,968","access":{"label":"Sum"}}}}"#,
    );
    screen.update();
    assert_eq!(screen.text(node_id("sum")), Some(heard("1,968", None)));
}

/// The run of field `field` that holds char `at` (as the adapter names a
/// position: AT-SPI's offsets made runs).
fn position(screen: &Screen, field: &str, run: usize, character_index: usize) -> TextPosition {
    let node = screen.heard(node_id(field)).unwrap();
    TextPosition {
        node: node.children()[run],
        character_index,
    }
}

#[test]
fn an_agent_sets_a_fields_text_and_selection() {
    let mut screen = Screen::new(FORM);
    screen.update();
    let (sum, note) = (node_id("sum"), node_id("note"));
    let value = |text: &str| ActionData::Value(text.into());

    // SetTextContents: the whole value.
    let set = value("Drafts");
    assert_eq!(
        screen.targets().request(Action::SetValue, sum, Some(&set)),
        Some(Request::SetText("sum", "Drafts".into()))
    );
    // ReplaceSelectedText: InsertText and DeleteText, after a selection.
    let insert = value(", bread");
    assert_eq!(
        screen
            .targets()
            .request(Action::ReplaceSelectedText, note, Some(&insert)),
        Some(Request::InsertText("note", ", bread".into()))
    );
    // A selection in the runs: chars of the field, across its lines.
    let selection = TextSelection {
        anchor: position(&screen, "note", 0, 4),
        focus: position(&screen, "note", 1, 3),
    };
    let data = ActionData::SetTextSelection(selection);
    assert_eq!(
        screen
            .targets()
            .request(Action::SetTextSelection, note, Some(&data)),
        Some(Request::Select("note", 4, 12))
    );
    // Another field's runs name nothing here.
    let elsewhere = TextSelection {
        anchor: position(&screen, "sum", 0, 0),
        focus: position(&screen, "sum", 0, 1),
    };
    let data = ActionData::SetTextSelection(elsewhere);
    assert_eq!(
        screen
            .targets()
            .request(Action::SetTextSelection, note, Some(&data)),
        None
    );
    // Without the text, or on what is not a field: nothing.
    assert_eq!(screen.targets().request(Action::SetValue, sum, None), None);
    assert_eq!(
        screen
            .targets()
            .request(Action::SetValue, NodeId(1), Some(&set)),
        None
    );
}

#[test]
fn read_only_retracts_edit_actions_but_preserves_focus_and_selection() {
    let mut screen = Screen::new(FORM);
    screen.update();
    screen.patch(
        r#"{"op":"set","id":"sum","node":{"type":"input","props":{"id":"sum","value":"492","readOnly":true}}}"#,
    );
    screen.update();
    let sum = node_id("sum");
    let node = screen.heard(sum).unwrap();
    assert!(node.is_read_only());
    assert!(node.supports_action(Action::Focus));
    assert!(node.supports_action(Action::SetTextSelection));
    let set = ActionData::Value("changed".into());
    for action in [Action::SetValue, Action::ReplaceSelectedText] {
        assert!(!node.supports_action(action));
        assert_eq!(screen.targets().request(action, sum, Some(&set)), None);
    }
    let selection = ActionData::SetTextSelection(TextSelection {
        anchor: position(&screen, "sum", 0, 0),
        focus: position(&screen, "sum", 0, 2),
    });
    assert_eq!(
        screen
            .targets()
            .request(Action::SetTextSelection, sum, Some(&selection)),
        Some(Request::Select("sum", 0, 2))
    );
}

#[test]
fn a_fields_text_is_offered_for_editing() {
    let mut screen = Screen::new(FORM);
    screen.update();
    for field in ["sum", "note", "search", "pw"] {
        let node = screen.heard(node_id(field)).unwrap();
        for action in [
            Action::SetValue,
            Action::ReplaceSelectedText,
            Action::SetTextSelection,
        ] {
            assert!(node.supports_action(action), "{field} takes {action:?}");
        }
    }
}

#[test]
fn what_can_be_pressed_or_focused_without_a_name_is_found() {
    let mut screen = Screen::new(
        r#"{"type":"view","props":{"id":"1"},"children":[
            {"type":"view","props":{"id":"close","onPress":true},"children":[{"type":"svg","props":{"markup":"<svg/>"}}]},
            {"type":"view","props":{"id":"ok","onPress":true},"children":[{"type":"view","props":{"id":"in"},"children":[{"type":"text","children":["OK"]}]}]},
            {"type":"view","props":{"id":"x","onPress":true,"access":{"label":"Close"}}},
            {"type":"input","props":{"id":"bare","value":"words are not a name"}},
            {"type":"input","props":{"id":"named","value":"","placeholder":"Search"}}
        ]}"#,
    );
    screen.update();
    assert_eq!(screen.nameless(), ["bare", "close"]);
}

#[test]
fn a_secure_field_with_another_role_is_still_secret() {
    // `secure` decides, never the role: a secure field that says it is a
    // search (or a combo box) publishes a bullet a character, typed or not.
    let mut screen = Screen::new(
        r#"{"type":"view","props":{"id":"1"},"children":[
            {"type":"input","props":{"id":"pin","value":"secret","secure":true,"access":{"role":"search","label":"PIN"}}},
            {"type":"input","props":{"id":"code","value":"","secure":true,"access":{"role":"combobox","label":"Code"}}}
        ]}"#,
    );
    screen.update();
    let bullets = |count: usize| "\u{2022}".repeat(count);
    let pin = node_id("pin");
    assert_eq!(screen.heard(pin).unwrap().role(), Role::SearchInput);
    assert_eq!(screen.text(pin).unwrap().text, bullets(6));

    screen.focus(Some("pin"), Some("secret!"));
    screen.update();
    let text = screen.text(pin).unwrap();
    assert_eq!(
        (text.text, text.count, text.caret),
        (bullets(7), 7, Some(7))
    );
    assert_eq!(
        screen.heard(pin).unwrap().value(),
        Some(bullets(7).as_str())
    );

    screen.focus(Some("code"), Some("4821"));
    screen.update();
    let code = node_id("code");
    assert_eq!(screen.text(code).unwrap().text, bullets(4));
    assert_eq!(
        screen.heard(code).unwrap().value(),
        Some(bullets(4).as_str())
    );
}
