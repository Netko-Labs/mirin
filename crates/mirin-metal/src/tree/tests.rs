//! Parsing trees strictly.

use super::*;

#[test]
fn key_views_are_collected() {
    let tree = parse_tree(
        r##"{"type":"view","props":{"id":"root"},"children":[{"type":"view","props":{"id":"term","onKeyDown":true,"onWheel":true}}]}"##,
    )
    .expect("onKeyDown and onWheel must parse");
    let mut ids = Vec::new();
    collect_key_ids(&tree, &mut ids);
    assert_eq!(ids, vec!["term".to_string()]);
}

#[test]
fn drag_region_is_a_view_prop() {
    let tree = parse_tree(r##"{"type":"view","props":{"id":"bar","dragRegion":true}}"##)
        .expect("a drag region must parse");
    let NodeSpec::View { props, .. } = &tree else {
        panic!("root must be a view");
    };
    assert!(props.drag_region);
    let plain = parse_tree(r##"{"type":"view","props":{"id":"bar"}}"##).expect("plain view");
    let NodeSpec::View { props, .. } = &plain else {
        panic!("root must be a view");
    };
    assert!(!props.drag_region);
}

#[test]
fn a_view_may_ask_for_a_resize_cursor() {
    let tree = parse_tree(r##"{"type":"view","props":{"id":"grip","cursor":"col-resize"}}"##)
        .expect("a cursor must parse");
    let NodeSpec::View { props, .. } = &tree else {
        panic!("root must be a view");
    };
    assert!(matches!(props.cursor, Some(Cursor::ColResize)));
    assert!(parse_tree(r##"{"type":"view","props":{"id":"grip","cursor":"zoom"}}"##).is_err());
}

#[test]
fn parses_a_nested_tree() {
    let tree = parse_tree(
        r##"{
          "type": "view",
          "props": {"direction": "row", "gap": 8, "background": "#111114", "fill": true},
          "children": [
            {"type": "text", "props": {"size": 24, "color": "#f4f4f5", "weight": "bold"}, "children": ["hello"]},
            {"type": "view", "props": {"id": "cta", "onPress": true, "scroll": true}},
            {"type": "input", "props": {"id": "sql", "value": "select 1", "multiline": true, "onSubmit": true}}
          ]
        }"##,
    )
    .expect("valid tree must parse");
    let NodeSpec::View { props, children } = &tree else {
        panic!("root must be a view");
    };
    assert_eq!(props.direction, Direction::Row);
    assert_eq!(props.gap, 8.0);
    assert!(props.fill);
    assert_eq!(children.len(), 3);
    let NodeSpec::View { props, .. } = &children[1] else {
        panic!("second child must be a view");
    };
    assert_eq!(props.id.as_deref(), Some("cta"));
    assert!(props.on_press && props.scroll);
    let mut inputs = Vec::new();
    collect_inputs(&tree, &mut inputs);
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].id, "sql");
    assert!(inputs[0].multiline && inputs[0].on_submit);
    assert!(!inputs[0].focus_next_on_submit);
}

#[test]
fn an_input_can_move_the_keyboard_on_at_enter() {
    let tree = parse_tree(
        r#"{"type":"input","props":{"id":"title","value":"","onSubmit":true,"focusNextOnSubmit":true}}"#,
    )
    .expect("valid tree must parse");
    let mut inputs = Vec::new();
    collect_inputs(&tree, &mut inputs);
    assert!(inputs[0].on_submit && inputs[0].focus_next_on_submit);
    assert!(!inputs[0].submit_on_enter);
}

#[test]
fn a_multiline_input_can_submit_at_enter() {
    let tree = parse_tree(
        r#"{"type":"input","props":{"id":"title","value":"","multiline":true,"submitOnEnter":true}}"#,
    )
    .expect("valid tree must parse");
    let mut inputs = Vec::new();
    collect_inputs(&tree, &mut inputs);
    assert!(inputs[0].multiline && inputs[0].submit_on_enter);
    assert!(!inputs[0].insert_tab);
}

#[test]
fn a_multiline_input_can_type_tabs() {
    let tree = parse_tree(
        r#"{"type":"input","props":{"id":"text","value":"","multiline":true,"insertTab":true}}"#,
    )
    .expect("valid tree must parse");
    let mut inputs = Vec::new();
    collect_inputs(&tree, &mut inputs);
    assert!(inputs[0].insert_tab);
    assert!(!inputs[0].shift_tab_key);
    assert_eq!(inputs[0].tab_size, None);
}

#[test]
fn a_multiline_input_can_give_shift_tab_to_the_driver() {
    let tree = parse_tree(
        r#"{"type":"input","props":{"id":"note","value":"","multiline":true,"insertTab":true,"shiftTabKey":true}}"#,
    )
    .expect("valid tree must parse");
    let mut inputs = Vec::new();
    collect_inputs(&tree, &mut inputs);
    assert!(inputs[0].insert_tab && inputs[0].shift_tab_key);
}

#[test]
fn an_input_can_set_its_tab_stops() {
    let tree = parse_tree(r#"{"type":"input","props":{"id":"text","value":"a\tb","tabSize":8}}"#)
        .expect("valid tree must parse");
    let mut inputs = Vec::new();
    collect_inputs(&tree, &mut inputs);
    assert_eq!(inputs[0].tab_size, Some(8));
}

#[test]
fn a_text_can_set_its_tab_stops() {
    let tree = parse_tree(r#"{"type":"text","props":{"tabSize":8},"children":["a\tb"]}"#)
        .expect("valid tree must parse");
    let NodeSpec::Text { props, .. } = tree else {
        panic!("a text node");
    };
    assert_eq!(props.tab_size, Some(8));
    let plain = parse_tree(r#"{"type":"text","props":{},"children":["a"]}"#).expect("valid tree");
    let NodeSpec::Text { props, .. } = plain else {
        panic!("a text node");
    };
    assert_eq!(props.tab_size, None);
}

#[test]
fn rejects_unknown_fields_and_types() {
    assert!(parse_tree(r#"{"type":"canvas","props":{}}"#).is_err());
    assert!(parse_tree(r#"{"type":"view","props":{"bogus":1}}"#).is_err());
    assert!(parse_tree(r#"{"type":"input","props":{"value":"x"}}"#).is_err());
}

#[test]
fn parses_colors_strictly() {
    assert_eq!(parse_color("#fff"), Some(0xffffffff));
    assert_eq!(parse_color("#123456"), Some(0x123456ff));
    assert_eq!(parse_color("#12345680"), Some(0x12345680));
    assert_eq!(parse_color("#12345"), None);
    assert_eq!(parse_color("#gggggg"), None);
    assert_eq!(parse_color("#+ff"), None);
    assert_eq!(parse_color("#+01234"), None);
    assert_eq!(parse_color("#+ffeecc0"), None);
    assert_eq!(parse_color("#Ｆff0"), None);
    assert_eq!(parse_color("123456"), None);
}

#[test]
fn the_hover_view_is_the_first_with_on_pointer_and_pointer_hover() {
    let tree = parse_tree(
        r##"{"type":"view","props":{"id":"root"},"children":[{"type":"view","props":{"id":"plain","onPointer":true}},{"type":"view","props":{"id":"picker","onPointer":true,"pointerHover":true}},{"type":"view","props":{"id":"later","onPointer":true,"pointerHover":true}}]}"##,
    )
    .expect("pointerHover must parse");
    assert_eq!(crate::pointer::hover_target(&tree), Some("picker"));
    let none = parse_tree(r##"{"type":"view","props":{"id":"root","pointerHover":true}}"##)
        .expect("pointerHover alone must parse");
    assert_eq!(crate::pointer::hover_target(&none), None);
}
