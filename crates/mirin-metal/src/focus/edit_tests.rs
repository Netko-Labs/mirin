//! A field's editing menu (`{"edit":{"id","command"}}`): select all, cut,
//! paste and copy do in the field what its keys do, and the driver hears
//! the change. A secure field never gives its words away.

use sumi::TestAppContext;

use super::tests::{command, heard, open};
use super::{FieldEdit, FocusCommand};
use crate::events::EventKind;

const FIELDS: &str = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
  {"type":"input","props":{"id":"name","value":"Alex Kim","onChange":true}},
  {"type":"input","props":{"id":"secret","value":"hunter2","secure":true,"onChange":true}}]}"##;

fn edit(id: &str, command: FieldEdit) -> FocusCommand {
    FocusCommand::Edit {
        id: id.to_owned(),
        command,
    }
}

fn changes(heard: Vec<(String, EventKind)>) -> Vec<(String, String)> {
    heard
        .into_iter()
        .filter_map(|(id, kind)| match kind {
            EventKind::Change { value, .. } => Some((id, value)),
            _ => None,
        })
        .collect()
}

#[sumi::test]
fn select_all_cut_and_paste_work_a_field_as_its_keys_do(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, FIELDS);
    heard(&rx);
    command(&view, cx, edit("name", FieldEdit::SelectAll));
    command(&view, cx, edit("name", FieldEdit::Cut));
    assert_eq!(changes(heard(&rx)), [("name".to_owned(), String::new())]);
    command(&view, cx, edit("name", FieldEdit::Paste));
    command(&view, cx, edit("name", FieldEdit::Paste));
    assert_eq!(
        changes(heard(&rx)),
        [
            ("name".to_owned(), "Alex Kim".to_owned()),
            ("name".to_owned(), "Alex KimAlex Kim".to_owned())
        ]
    );
}

#[sumi::test]
fn a_secure_field_neither_copies_nor_cuts(cx: &mut TestAppContext) {
    let (view, cx, rx) = open(cx, FIELDS);
    command(&view, cx, edit("name", FieldEdit::SelectAll));
    command(&view, cx, edit("name", FieldEdit::Copy));
    command(&view, cx, edit("secret", FieldEdit::SelectAll));
    command(&view, cx, edit("secret", FieldEdit::Cut));
    command(&view, cx, edit("secret", FieldEdit::Copy));
    heard(&rx);
    // What the clipboard holds is still the name, and the secret is whole.
    command(&view, cx, edit("name", FieldEdit::Paste));
    assert_eq!(
        changes(heard(&rx)),
        [("name".to_owned(), "Alex Kim".to_owned())]
    );
}
