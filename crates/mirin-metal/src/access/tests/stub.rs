//! A window nothing has read (`stub.rs`): what is published of it, and that
//! its first reader has the whole tree, as if it had been there all along.

use super::changes::LAUNCHER;
use super::screen::Screen;
use crate::access::tree::{node_id, ROOT};

#[test]
fn a_window_nobody_reads_is_itself_and_the_keyboard() {
    let mut screen = Screen::new(LAUNCHER);
    assert_eq!(screen.update_unread(), (vec![ROOT], ROOT));

    let field = node_id("field");
    screen.focus(Some("field"), Some("wi"));
    let (nodes, focus) = screen.update_unread();
    assert_eq!((nodes.len(), focus), (2, field));
    let said = screen.heard(field).expect("the field is up");
    assert_eq!(said.value(), None, "what is typed is not in it");

    // A focusable view as well; not one that is only pressed, or is gone.
    screen.focus(Some("r3"), None);
    assert_eq!(screen.update_unread().1, node_id("r3"));
    for id in ["r1", "gone"] {
        screen.focus(Some(id), None);
        assert_eq!(screen.update_unread(), (vec![ROOT], ROOT), "{id}");
    }
}

#[test]
fn the_first_reader_has_the_whole_tree() {
    let mut screen = Screen::new(LAUNCHER);
    screen.focus(Some("pw"), Some("hunter2"));
    screen.update_unread();
    screen.patch(r#"{"op":"remove","id":"r1"}"#);
    screen.update_unread();
    // `update` compares what AccessKit has with a tree made from nothing.
    let whole = screen.update().sent;
    assert_eq!(screen.update().sent, 0, "nothing was held back");

    // And once accessibility was off and on again, over what was read.
    screen.update_unread();
    assert_eq!(screen.update().sent, whole);
}
