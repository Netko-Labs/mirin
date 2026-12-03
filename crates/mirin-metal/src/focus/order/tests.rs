//! The focus order's rules, without a window.

use super::*;
use crate::tree::parse_tree;

fn order(json: &str) -> Order {
    Order::of(&parse_tree(json).expect("test tree must parse"))
}

fn tab(order: &Order, from: Option<&str>) -> Option<String> {
    order.tab(from, false, &HashMap::new())
}

const FORM: &str = r##"{"type":"view","props":{"id":"root","focusRingColor":"#112233"},"children":[
    {"type":"input","props":{"id":"name"}},
    {"type":"view","props":{"id":"seg","focusGroup":true},"children":[
        {"type":"view","props":{"id":"a","focusable":true,"onPress":true}},
        {"type":"view","props":{"id":"b","focusable":true,"onPress":true,"access":{"selected":true}}},
        {"type":"view","props":{"id":"c","focusable":true,"onPress":true}}]},
    {"type":"view","props":{"id":"plain","onPress":true}},
    {"type":"view","props":{"id":"ok","focusable":true,"onPress":true,"focusRingColor":"#445566"}}]}"##;

#[test]
fn tab_walks_fields_and_views_in_order_and_wraps() {
    let order = order(FORM);
    // From the window itself: the first stop.
    assert_eq!(tab(&order, None).as_deref(), Some("name"));
    // Into the group at its selected member; a view without focusable is skipped.
    assert_eq!(tab(&order, Some("name")).as_deref(), Some("b"));
    assert_eq!(tab(&order, Some("b")).as_deref(), Some("ok"));
    assert_eq!(tab(&order, Some("ok")).as_deref(), Some("name"));
    // Shift+Tab goes back, and from the window to the last stop.
    let back = |from| order.tab(from, true, &HashMap::new());
    assert_eq!(back(None).as_deref(), Some("ok"));
    assert_eq!(back(Some("ok")).as_deref(), Some("b"));
    assert_eq!(back(Some("a")).as_deref(), Some("name"));
}

#[test]
fn autofocus_goes_to_the_first_field_asking_inside_the_trap() {
    let order = order(
        r##"{"type":"view","props":{"id":"root"},"children":[
        {"type":"input","props":{"id":"behind"}},
        {"type":"view","props":{"id":"sheet","focusTrap":true},"children":[
            {"type":"input","props":{"id":"first"}},
            {"type":"input","props":{"id":"second"}}]}]}"##,
    );
    // Document order, whichever order they are asked in.
    assert_eq!(order.autofocus(&["second", "first"]), Some("first"));
    assert_eq!(order.autofocus(&["first", "second"]), Some("first"));
    // A field the trap holds wins over one behind it, though that one comes first.
    assert_eq!(order.autofocus(&["behind", "second"]), Some("second"));
    // Alone, even behind the trap, it still asks (the settle after takes it back).
    assert_eq!(order.autofocus(&["behind"]), Some("behind"));
    assert_eq!(order.autofocus(&[]), None);
}

#[test]
fn a_group_is_entered_where_the_keyboard_last_was() {
    let order = order(FORM);
    let last = HashMap::from([("seg".to_owned(), "c".to_owned())]);
    assert_eq!(order.tab(Some("name"), false, &last).as_deref(), Some("c"));
    // A member that left the tree is forgotten: the selected one again.
    let gone = HashMap::from([("seg".to_owned(), "z".to_owned())]);
    assert_eq!(order.tab(Some("name"), false, &gone).as_deref(), Some("b"));
}

#[test]
fn arrows_move_inside_a_group_and_stop_at_its_ends() {
    let order = order(FORM);
    assert_eq!(order.arrow("b", 1).as_deref(), Some("c"));
    assert_eq!(order.arrow("b", -1).as_deref(), Some("a"));
    assert_eq!(order.arrow("a", -1), None);
    assert_eq!(order.arrow("c", 1), None);
    // Outside a group the arrows are not the focus model's.
    assert_eq!(order.arrow("ok", 1), None);
    assert_eq!(order.arrow("name", 1), None);
}

#[test]
fn home_and_end_go_to_a_groups_first_and_last_member() {
    let order = order(FORM);
    assert_eq!(order.group_end("b", false).as_deref(), Some("a"));
    assert_eq!(order.group_end("b", true).as_deref(), Some("c"));
    // Already there: nothing moves (and nothing is pressed again).
    assert_eq!(order.group_end("a", false), None);
    assert_eq!(order.group_end("c", true), None);
    // Outside a group the keys are not the focus model's.
    assert_eq!(order.group_end("ok", true), None);
    assert_eq!(order.group_end("name", false), None);
}

#[test]
fn home_and_end_stay_inside_the_shown_trap() {
    let order = order(
        r##"{"type":"view","props":{"id":"root"},"children":[
        {"type":"view","props":{"id":"menu","focusGroup":true},"children":[
            {"type":"view","props":{"id":"one","focusable":true}},
            {"type":"view","props":{"id":"sheet","focusTrap":true},"children":[
                {"type":"view","props":{"id":"two","focusable":true}},
                {"type":"view","props":{"id":"three","focusable":true}}]}]}]}"##,
    );
    // `one` is behind the trap: Home stops at the first member it holds.
    assert_eq!(order.group_end("three", false).as_deref(), Some("two"));
    assert_eq!(order.group_end("two", true).as_deref(), Some("three"));
}

#[test]
fn the_ring_takes_the_nearest_color() {
    let order = order(FORM);
    assert_eq!(order.stop("a").map(|stop| stop.ring), Some(0x1122_33ff));
    assert_eq!(order.stop("ok").map(|stop| stop.ring), Some(0x4455_66ff));
    let bare = super::Order::of(
        &parse_tree(r##"{"type":"view","props":{"id":"x","focusable":true}}"##)
            .expect("a bare focusable view must parse"),
    );
    assert_eq!(bare.stop("x").map(|stop| stop.ring), Some(DEFAULT_RING));
}

#[test]
fn a_shown_ring_takes_the_nearest_color_and_needs_no_stop() {
    let tree = parse_tree(
        r##"{"type":"view","props":{"focusRingColor":"#6e56cf"},"children":[
            {"type":"view","props":{"id":"tile","focusRingShown":true}},
            {"type":"view","props":{"id":"rest"}}
        ]}"##,
    )
    .expect("a grid of tiles must parse");
    let order = super::Order::of(&tree);
    assert_eq!(order.shown_look("tile"), Some((0x6e56_cfff, None)));
    assert_eq!(order.shown_look("rest"), None);
    // It is drawn, not a place Tab goes.
    assert!(order.stop("tile").is_none());
}

#[test]
fn a_gap_is_the_nearest_one_set_for_stops_and_shown_rings() {
    let tree = parse_tree(
        r##"{"type":"view","props":{"focusRingColor":"#6e56cf"},"children":[
            {"type":"view","props":{"id":"plain","focusable":true}},
            {"type":"view","props":{"id":"lit","focusRingGapColor":"#ffffff","focusable":true},"children":[
                {"type":"view","props":{"id":"knob","focusable":true}},
                {"type":"view","props":{"id":"shown","focusRingShown":true}}
            ]}
        ]}"##,
    )
    .expect("a lit header with a knob must parse");
    let order = super::Order::of(&tree);
    assert_eq!(order.stop("plain").map(|stop| stop.gap), Some(None));
    assert_eq!(
        order.stop("lit").map(|stop| stop.gap),
        Some(Some(0xffff_ffff))
    );
    assert_eq!(
        order.stop("knob").map(|stop| (stop.ring, stop.gap)),
        Some((0x6e56_cfff, Some(0xffff_ffff)))
    );
    assert_eq!(
        order.shown_look("shown"),
        Some((0x6e56_cfff, Some(0xffff_ffff)))
    );
}

#[test]
fn a_trap_keeps_tab_inside_it() {
    let order = order(
        r##"{"type":"view","props":{"id":"root"},"children":[
        {"type":"view","props":{"id":"behind","focusable":true}},
        {"type":"view","props":{"id":"sheet","focusTrap":true},"children":[
            {"type":"input","props":{"id":"field"}},
            {"type":"view","props":{"id":"cancel","focusable":true}}]}]}"##,
    );
    assert_eq!(order.trap(), Some("sheet"));
    assert_eq!(tab(&order, None).as_deref(), Some("field"));
    assert_eq!(tab(&order, Some("field")).as_deref(), Some("cancel"));
    assert_eq!(tab(&order, Some("cancel")).as_deref(), Some("field"));
    // What is behind the sheet can't have the keyboard, and Tab from it enters the sheet.
    assert!(!order.reachable("behind"));
    assert!(order.reachable("cancel"));
    assert_eq!(tab(&order, Some("behind")).as_deref(), Some("field"));
}

#[test]
fn nothing_to_reach_is_none() {
    let order = order(r##"{"type":"view","props":{"id":"root","onPress":true}}"##);
    assert_eq!(tab(&order, None), None);
}

#[test]
fn the_last_window_key_view_hears_the_keys() {
    let order = order(
        r##"{"type":"view","props":{"id":"root"},"children":[
        {"type":"view","props":{"id":"keys","onWindowKey":true}},
        {"type":"view","props":{"id":"menu","focusGroup":true,"selectsOnFocus":true},"children":[
            {"type":"view","props":{"id":"menu-keys","onWindowKey":true}}]}]}"##,
    );
    assert_eq!(order.window_key(), Some("menu-keys"));
    assert!(order.selects("menu"));
    assert!(!order.selects("root"));
}
