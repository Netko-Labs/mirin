//! What a node says beyond a button's or a field's: the roles of menus,
//! radios, sliders, trees; checked, pressed, invalid, required, read-only
//! and the rest of `accessibilityState`; a value and its range; the nodes
//! that name it, describe it and that it controls (by `nativeId`); and a
//! screen reader's steps of a value.

use accesskit::{Action, ActionData, Invalid, Orientation, Role, Toggled};

use super::screen::Screen;
use crate::access::roles::role_of;
use crate::access::tree::{node_id, Request};
use crate::events::AccessAction;
use crate::tree::parse_tree;

#[test]
fn every_role_the_driver_names_is_one_a_screen_reader_knows() {
    let roles = [
        ("radio", Role::RadioButton),
        ("radiogroup", Role::RadioGroup),
        ("slider", Role::Slider),
        ("progressbar", Role::ProgressIndicator),
        ("tabpanel", Role::TabPanel),
        ("separator", Role::Splitter),
        ("tooltip", Role::Tooltip),
        ("toolbar", Role::Toolbar),
        ("menubar", Role::MenuBar),
        ("menuitemcheckbox", Role::MenuItemCheckBox),
        ("menuitemradio", Role::MenuItemRadio),
        ("spinbutton", Role::SpinButton),
        ("tree", Role::Tree),
        ("treeitem", Role::TreeItem),
    ];
    for (name, role) in roles {
        assert_eq!(role_of(name), Some(role), "{name}");
    }
}

const STATES: &str = r##"{"type":"view","props":{"id":"1"},"children":[
    {"type":"view","props":{"id":"all","onPress":true,"focusable":true,
      "access":{"role":"checkbox","label":"All","checked":"mixed"}}},
    {"type":"view","props":{"id":"bold","onPress":true,"access":{"role":"button","label":"Bold","pressed":true}}},
    {"type":"view","props":{"id":"italic","onPress":true,"access":{"role":"button","label":"Italic","pressed":false}}},
    {"type":"view","props":{"id":"list","access":{"role":"listbox","label":"Files","multiselectable":true,"orientation":"vertical"}}},
    {"type":"input","props":{"id":"mail","value":"x@","access":{"label":"Mail","invalid":true,"required":true}}},
    {"type":"input","props":{"id":"key","value":"abc","access":{"label":"Key","readonly":true}}}
]}"##;

#[test]
fn states_say_mixed_pressed_invalid_required_read_only_and_how_a_list_runs() {
    let mut screen = Screen::new(STATES);
    screen.update();
    let node = |id: &str| screen.heard(node_id(id)).expect("a node");
    assert_eq!(node("all").toggled(), Some(Toggled::Mixed));
    // A button with a pressed state is a toggle button (AT-SPI `TOGGLE_BUTTON`).
    assert_eq!(node("bold").toggled(), Some(Toggled::True));
    assert_eq!(node("italic").toggled(), Some(Toggled::False));
    let list = node("list");
    assert!(list.is_multiselectable());
    assert_eq!(list.orientation(), Some(Orientation::Vertical));
    let mail = node("mail");
    assert_eq!(mail.invalid(), Some(Invalid::True));
    assert!(mail.is_required());
    assert!(node("key").is_read_only());
    assert!(!mail.is_read_only());
}

#[test]
fn a_text_grid_is_heard_as_its_lines_and_a_blank_one_is_not() {
    let mut screen = Screen::new(
        r#"{"type":"view","props":{"id":"1","access":{"role":"group"}},"children":[
        {"type":"textgrid","props":{"columns":8,"cellWidth":8,"cellHeight":16,"lines":[
          [{"x":0,"width":1,"text":"$"},{"x":2,"width":2,"text":"ls"}],[{"x":0,"width":3,"text":"src"}]]}},
        {"type":"textgrid","props":{"columns":8,"cellWidth":8,"cellHeight":16,"lines":[[]]}}]}"#,
    );
    screen.update();
    let group = screen.heard(node_id("1")).expect("the group");
    assert_eq!(group.children().len(), 1);
    let grid = screen.heard(group.children()[0]).expect("the grid");
    assert_eq!(grid.role(), Role::Label);
    assert_eq!(grid.value(), Some("$ ls\nsrc"));
}

#[test]
fn a_tristate_is_true_false_or_mixed_and_nothing_else() {
    let parses = |state: &str| {
        parse_tree(&format!(
            r#"{{"type":"view","props":{{"access":{{"checked":{state}}}}}}}"#
        ))
        .is_ok()
    };
    assert!(parses("true") && parses("false") && parses(r#""mixed""#));
    assert!(!parses(r#""partial""#) && !parses("1"));
    // Unknown fields are refused, as everywhere.
    assert!(parse_tree(r#"{"type":"view","props":{"access":{"valueNow":3}}}"#).is_err());
    assert!(parse_tree(r#"{"type":"view","props":{"access":{"value":{"step":1}}}}"#).is_err());
    assert!(
        parse_tree(r#"{"type":"view","props":{"access":{"orientation":"diagonal"}}}"#).is_err()
    );
}

const VOLUME: &str = r##"{"type":"view","props":{"id":"1"},"children":[
    {"type":"view","props":{"id":"volume","focusable":true,"onAccessAction":true,
      "access":{"role":"slider","label":"Volume","value":{"min":0,"max":100,"now":40,"text":"40%"}}},
     "children":[{"type":"view","props":{"id":"thumb"}}]},
    {"type":"view","props":{"id":"load","access":{"role":"progressbar","label":"Loading","value":{"min":0,"max":1,"now":0.25}}}}
]}"##;

#[test]
fn a_slider_has_its_value_and_range_and_steps_when_asked() {
    let mut screen = Screen::new(VOLUME);
    screen.update();
    let volume = screen.heard(node_id("volume")).expect("the slider");
    assert_eq!(volume.role(), Role::Slider);
    assert_eq!(volume.numeric_value(), Some(40.0));
    assert_eq!(volume.min_numeric_value(), Some(0.0));
    assert_eq!(volume.max_numeric_value(), Some(100.0));
    assert_eq!(volume.value(), Some("40%"), "its words are what is read");
    assert!(volume.supports_action(Action::Increment));
    assert!(volume.supports_action(Action::Decrement));
    let load = screen.heard(node_id("load")).expect("the progress bar");
    assert_eq!(load.numeric_value(), Some(0.25));
    assert!(
        !load.supports_action(Action::Increment),
        "nobody adjusts it"
    );

    let targets = screen.targets();
    let id = node_id("volume");
    assert_eq!(
        targets.request(Action::Increment, id, None),
        Some(Request::Adjust("volume", AccessAction::Increment))
    );
    assert_eq!(
        targets.request(Action::Decrement, id, None),
        Some(Request::Adjust("volume", AccessAction::Decrement))
    );
    // AT-SPI's SetCurrentValue: one step toward it.
    let asked = |value: f64| ActionData::NumericValue(value);
    assert_eq!(
        targets.request(Action::SetValue, id, Some(&asked(90.0))),
        Some(Request::Adjust("volume", AccessAction::Increment))
    );
    assert_eq!(
        targets.request(Action::SetValue, id, Some(&asked(10.0))),
        Some(Request::Adjust("volume", AccessAction::Decrement))
    );
    assert_eq!(
        targets.request(Action::SetValue, id, Some(&asked(40.0))),
        None
    );
    assert_eq!(
        targets.request(Action::Increment, node_id("load"), None),
        None
    );
}

const DIALOG: &str = r##"{"type":"view","props":{"id":"1"},"children":[
    {"type":"view","props":{"id":"tabs","access":{"role":"tablist"}},"children":[
      {"type":"view","props":{"id":"tab","onPress":true,
        "access":{"role":"tab","label":"General","controls":["panel","nobody"]}}}]},
    {"type":"view","props":{"id":"panel","nativeId":"panel","access":{"role":"tabpanel","labelledBy":"x"}}},
    {"type":"view","props":{"id":"ask","access":{"role":"dialog","labelledBy":["title"],"describedBy":["body","gone"]}},"children":[
      {"type":"text","props":{"id":"t","nativeId":"title"},"children":["Delete the file?"]},
      {"type":"view","props":{"id":"body","nativeId":"body"},"children":[
        {"type":"text","children":["It can't be"]},
        {"type":"text","children":["undone."]}]},
      {"type":"view","props":{"id":"yes","onPress":true,"focusable":true,"access":{"labelledBy":["title"]}}}]}
]}"##;

#[test]
fn relations_name_nodes_that_are_there_and_leave_out_the_rest() {
    // `labelledBy` as one name (a string) is refused: the driver sends a list.
    assert!(parse_tree(DIALOG).is_err());
    let dialog = DIALOG.replace(r#""labelledBy":"x""#, r#""labelledBy":["x"]"#);
    let mut screen = Screen::new(&dialog);
    screen.update();
    let ask = screen.heard(node_id("ask")).expect("the dialog");
    assert_eq!(ask.label(), Some("Delete the file?"));
    assert_eq!(ask.description(), Some("It can't be undone."));
    assert_eq!(ask.labelled_by().len(), 1);
    let tab = screen.heard(node_id("tab")).expect("the tab");
    assert_eq!(
        tab.controls(),
        &[node_id("panel")],
        "the name nobody has is left out"
    );
    let panel = screen.heard(node_id("panel")).expect("the panel");
    assert!(panel.labelled_by().is_empty() && panel.label().is_none());
    // A pressable view with no words of its own is named by what labels it.
    assert!(screen.nameless().is_empty(), "{:?}", screen.nameless());

    // The body goes: the dialog says less, in the same update.
    screen.patch(r#"{"op":"remove","id":"body"}"#);
    screen.update();
    let ask = screen.heard(node_id("ask")).expect("the dialog");
    assert_eq!(ask.description(), None);
    // The panel goes: the tab controls nothing.
    screen.patch(r#"{"op":"remove","id":"panel"}"#);
    screen.update();
    assert!(screen.heard(node_id("tab")).unwrap().controls().is_empty());
    // And comes back: named again.
    screen.patch(
        r#"{"op":"insert","parent":"1","node":{"type":"view","props":{"id":"panel2","nativeId":"panel"}}}"#,
    );
    screen.update();
    assert_eq!(
        screen.heard(node_id("tab")).unwrap().controls(),
        &[node_id("panel2")]
    );
}

#[test]
fn a_named_texts_words_change_and_the_name_follows() {
    let dialog = DIALOG.replace(r#""labelledBy":"x""#, r#""labelledBy":["x"]"#);
    let mut screen = Screen::new(&dialog);
    screen.update();
    // Only the text changes: the dialog, which names it, is handed over again.
    screen.patch(
        r#"{"op":"set","id":"t","node":{"type":"text","props":{"id":"t","nativeId":"title"},"children":["Delete 3 files?"]}}"#,
    );
    screen.update();
    assert_eq!(
        screen.heard(node_id("ask")).unwrap().label(),
        Some("Delete 3 files?")
    );
    assert_eq!(
        screen.heard(node_id("yes")).unwrap().label(),
        Some("Delete 3 files?")
    );
}

#[test]
fn set_value_on_a_view_that_says_no_value_does_nothing() {
    let quiet = VOLUME.replace(r#""now":40,"#, "");
    let mut screen = Screen::new(&quiet);
    screen.update();
    let asked = ActionData::NumericValue(90.0);
    assert_eq!(
        screen
            .targets()
            .request(Action::SetValue, node_id("volume"), Some(&asked)),
        None,
        "no value to step from: not a step up from zero"
    );
}

#[test]
fn a_shared_native_id_stays_named_while_another_node_holds_it() {
    let dialog = DIALOG.replace(r#""labelledBy":"x""#, r#""labelledBy":["x"]"#);
    let mut screen = Screen::new(&dialog);
    screen.update();
    // A second panel takes the same name, then the first leaves.
    screen.patch(
        r#"{"op":"insert","parent":"1","node":{"type":"view","props":{"id":"panel2","nativeId":"panel"}}}"#,
    );
    screen.update();
    screen.patch(r#"{"op":"remove","id":"panel"}"#);
    screen.update();
    assert_eq!(
        screen.heard(node_id("tab")).unwrap().controls(),
        &[node_id("panel2")],
        "the name passes to the node still holding it"
    );
}
