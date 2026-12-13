//! One native application menu per host. A replacement is validated as a whole.

use serde::Deserialize;
use std::collections::HashSet;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::ApplicationMenu;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Group {
    label: String,
    #[serde(deserialize_with = "super::wire::records")]
    items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Item {
    Separator {},
    Command {
        id: String,
        label: String,
        shortcut: String,
        checked: bool,
        disabled: bool,
    },
}

fn label_ok(label: &str) -> bool {
    !label.trim().is_empty() && label.len() <= 256 && !label.chars().any(char::is_control)
}

/// The driver normalizes shortcuts to a single Command chord.
fn chord(shortcut: &str) -> Option<(&str, bool)> {
    let command = shortcut.strip_prefix("Cmd+")?;
    let key = command.strip_prefix("Shift+").unwrap_or(command);
    (key.len() == 1
        && key
            .bytes()
            .all(|v| v.is_ascii_uppercase() || v.is_ascii_digit()))
    .then_some((key, command != key))
}

pub(super) fn valid(groups: &[Group]) -> bool {
    let mut ids = HashSet::new();
    let mut shortcuts = HashSet::new();
    groups.len() <= 16
        && groups.iter().all(|group| {
            label_ok(&group.label)
                && (1..=64).contains(&group.items.len())
                && group.items.iter().all(|item| match item {
                    Item::Separator {} => true,
                    Item::Command {
                        id,
                        label,
                        shortcut,
                        ..
                    } => {
                        (1..=64).contains(&id.len())
                            && id
                                .bytes()
                                .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'_' | b'-'))
                            && ids.insert(id)
                            && label_ok(label)
                            && (shortcut.is_empty()
                                || (chord(shortcut).is_some() && shortcuts.insert(shortcut)))
                    }
                })
        })
}

#[cfg(test)]
mod tests {
    use super::super::wire::{DesktopError, DesktopRequest};
    use serde_json::{json, Value};

    #[test]
    fn menus_are_bounded_and_commands_are_unambiguous() {
        let parse = |menus: Value| {
            DesktopRequest::parse(
                &json!({"desktop":{
                    "id":1, "op":"setApplicationMenu", "menus":menus
                }})
                .to_string(),
            )
            .unwrap()
            .op
        };
        let cmd = json!({"type":"command","id":"save","label":"Save","shortcut":"Cmd+Shift+S","checked":false,"disabled":false});
        let group = json!({"label":"File","items":[cmd,{"type":"separator"}]});
        assert!(parse(json!([group])).is_ok());
        assert!(parse(json!([])).is_ok());
        for invalid in [
            json!([group, group]),
            json!([["File", [cmd]]]),
            json!([{"label":"File","items":[{"type":"separator","id":"quit"}]}]),
            json!([{"label":"File","items":[]}]),
            json!([{"label":"File\n","items":[cmd]}]),
            json!([{"label":"File","items":[["command","id","name","",false,false]]}]),
            json!(vec![group.clone(); 17]),
        ] {
            assert_eq!(parse(invalid), Err(DesktopError::Invalid));
        }
        for (field, value) in [
            ("label", json!("")),
            ("id", json!("x y")),
            ("shortcut", json!("Ctrl+Z")),
            ("disabled", json!(1)),
            ("shortcut", json!("Cmd+ß")),
            ("unknown", json!(true)),
        ] {
            let mut bad = group.clone();
            bad["items"][0][field] = value;
            assert_eq!(parse(json!([bad])), Err(DesktopError::Invalid));
        }
        let mut second = group.clone();
        second["items"][0]["id"] = json!("save_as");
        assert_eq!(parse(json!([group, second])), Err(DesktopError::Invalid));
    }
}
