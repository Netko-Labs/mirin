//! One native menu at a point of the window: a right click's, for example.
//! The driver names it, so a late update or close can't reach the next one.

use serde::Deserialize;
use std::collections::HashSet;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::PopupMenus;

use super::menu::{id_ok, label_ok};

const MAX_ROWS: usize = 512;
const MAX_DEPTH: usize = 4;

/// Where it opens, in logical pixels from the window's top left.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct At {
    x: f64,
    y: f64,
}

impl At {
    pub(super) fn valid(self) -> bool {
        self.x.abs() <= 16_384.0 && self.y.abs() <= 16_384.0
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Row {
    Separator {},
    Header {
        label: String,
    },
    Command {
        id: String,
        label: String,
        shortcut: String,
        checked: bool,
        disabled: bool,
    },
    Submenu {
        label: String,
        disabled: bool,
        #[serde(deserialize_with = "super::wire::records")]
        items: Vec<Row>,
    },
}

/// A shortcut as the row shows it. AppKit runs the row on it only while the
/// menu is open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Chord<'a> {
    command: bool,
    control: bool,
    option: bool,
    shift: bool,
    key: &'a str,
}

/// "Cmd+Ctrl+Alt+Shift+K", with any of the modifiers, in that order.
fn chord(shortcut: &str) -> Option<Chord<'_>> {
    let mut rest = shortcut;
    let mut held = |name: &str| match rest.strip_prefix(name) {
        Some(after) if !after.is_empty() => {
            rest = after;
            true
        }
        _ => false,
    };
    let chord = Chord {
        command: held("Cmd+"),
        control: held("Ctrl+"),
        option: held("Alt+"),
        shift: held("Shift+"),
        key: "",
    };
    (rest.len() == 1
        && rest
            .bytes()
            .all(|key| key.is_ascii_graphic() && !key.is_ascii_lowercase()))
    .then_some(Chord { key: rest, ..chord })
}

pub(super) fn valid(rows: &[Row]) -> bool {
    let mut left = MAX_ROWS;
    !rows.is_empty() && rows_ok(rows, MAX_DEPTH, &mut left, &mut HashSet::new())
}

fn rows_ok<'a>(
    rows: &'a [Row],
    depth: usize,
    left: &mut usize,
    ids: &mut HashSet<&'a str>,
) -> bool {
    if depth == 0 || rows.len() > *left {
        return false;
    }
    *left -= rows.len();
    rows.iter().all(|row| match row {
        Row::Separator {} => true,
        Row::Header { label } => label_ok(label),
        Row::Command {
            id,
            label,
            shortcut,
            ..
        } => {
            id_ok(id)
                && ids.insert(id)
                && label_ok(label)
                && (shortcut.is_empty() || chord(shortcut).is_some())
        }
        Row::Submenu { label, items, .. } => {
            label_ok(label) && !items.is_empty() && rows_ok(items, depth - 1, left, ids)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::wire::{DesktopError, DesktopRequest};
    use super::{chord, Chord};
    use serde_json::{json, Value};

    fn accepts(items: Value) -> bool {
        let op = DesktopRequest::parse(
            &json!({"desktop":{"id":1,"op":"popupMenu","menu":1,"at":{"x":4,"y":8.5},"items":items}})
                .to_string(),
        )
        .unwrap()
        .op;
        assert!(op.is_ok() || op == Err(DesktopError::Invalid));
        op.is_ok()
    }

    fn command(id: &str) -> Value {
        json!({"type":"command","id":id,"label":"Copy","shortcut":"Cmd+C","checked":false,"disabled":false})
    }

    #[test]
    fn rows_nest_and_stay_bounded() {
        let submenu =
            |items: Value| json!({"type":"submenu","label":"More","disabled":false,"items":items});
        let header = json!({"type":"header","label":"Spelling"});
        assert!(accepts(
            json!([header, command("a"), {"type":"separator"}, submenu(json!([command("b")]))])
        ));
        assert!(!accepts(json!([])));
        assert!(!accepts(json!([submenu(json!([]))])));
        assert!(!accepts(json!([
            command("a"),
            submenu(json!([command("a")]))
        ])));
        let rows = |count: usize| {
            (0..count)
                .map(|n| command(&n.to_string()))
                .collect::<Vec<_>>()
        };
        assert!(accepts(json!(rows(512))));
        assert!(!accepts(json!(rows(513))));
        let nested = |depth: usize| (1..depth).fold(command("a"), |row, _| submenu(json!([row])));
        assert!(accepts(json!([nested(4)])));
        assert!(!accepts(json!([nested(5)])));
        for (field, value) in [
            ("label", json!("a\nb")),
            ("id", json!("a b")),
            ("shortcut", json!("Shift+Cmd+C")),
            ("icon", json!("x")),
        ] {
            let mut bad = command("a");
            bad[field] = value;
            assert!(!accepts(json!([bad])), "{field}");
        }
    }

    #[test]
    fn a_chord_names_its_modifiers_in_one_order() {
        let key = |key| Chord {
            command: true,
            key,
            ..Chord::default()
        };
        assert_eq!(chord("Cmd+C"), Some(key("C")));
        assert_eq!(
            chord("Cmd+Alt+I"),
            Some(Chord {
                option: true,
                ..key("I")
            })
        );
        assert_eq!(chord("Cmd++"), Some(key("+")));
        for bad in ["", "Cmd+", "Cmd+c", "Cmd+Up", "Alt+Cmd+I", "Cmd+é"] {
            assert_eq!(chord(bad), None, "{bad}");
        }
    }
}
