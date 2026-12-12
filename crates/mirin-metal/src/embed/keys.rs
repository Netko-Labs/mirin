//! A sumi keystroke as the W3C `KeyboardEvent.key` value a `key` message
//! carries, so a producer (a browser engine) needs no table of sumi's own
//! key names.

use super::protocol::{modifiers, KeyAction};

/// The key value of a keystroke: the character it types when it types one,
/// a named key's W3C name otherwise, and "Unidentified" for the rest.
/// `key` is sumi's name for the key ("a", "enter", "left", "f5"), and
/// `key_char` what it types (`None` with control, for example).
pub(crate) fn key_value(key: &str, key_char: Option<&str>, shift: bool) -> String {
    if let Some(typed) = key_char.filter(|text| is_one_printable(text)) {
        return typed.to_owned();
    }
    if let Some(named) = named(key) {
        return named.to_owned();
    }
    if let Some(function) = function_key(key) {
        return function;
    }
    // Control and the like type nothing; the key's character still names it.
    if is_one_printable(key) {
        return if shift {
            key.to_uppercase()
        } else {
            key.to_owned()
        };
    }
    "Unidentified".to_owned()
}

/// The modifier keys that went down or came up between two states of the
/// modifier bits (`protocol::modifiers`), as key values, downs first: sumi
/// reports a modifier key alone only as a change of modifiers.
pub(crate) fn modifier_keys(held: u32, now: u32) -> Vec<(KeyAction, &'static str)> {
    const KEYS: [(u32, &str); 4] = [
        (modifiers::SHIFT, "Shift"),
        (modifiers::CONTROL, "Control"),
        (modifiers::ALT, "Alt"),
        (modifiers::SUPER, "Meta"),
    ];
    let downs = KEYS
        .iter()
        .filter(|(bit, _)| now & bit != 0 && held & bit == 0)
        .map(|&(_, name)| (KeyAction::Down, name));
    let ups = KEYS
        .iter()
        .filter(|(bit, _)| held & bit != 0 && now & bit == 0)
        .map(|&(_, name)| (KeyAction::Up, name));
    downs.chain(ups).collect()
}

/// Whether a keystroke is one of `pass` ("ctrl+l", "ctrl+shift+tab",
/// "super+1"): a shortcut the window hears instead of the producer. The
/// modifiers must be exactly those named (`ctrl`/`control`, `alt`, `shift`,
/// `super`/`meta`/`cmd`); the key is sumi's name for it ("l", "tab", "1"),
/// in any case.
pub(crate) fn passes(pass: &[String], held: u32, key: &str) -> bool {
    pass.iter().any(|accelerator| {
        let mut bits = 0;
        let mut named = None;
        for part in accelerator.split('+') {
            match part.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => bits |= modifiers::CONTROL,
                "alt" => bits |= modifiers::ALT,
                "shift" => bits |= modifiers::SHIFT,
                "super" | "meta" | "cmd" => bits |= modifiers::SUPER,
                "" => return false,
                other => named = Some(other.to_owned()),
            }
        }
        named.is_some_and(|named| named.eq_ignore_ascii_case(key)) && bits == held
    })
}

/// Text of more than one character a keystroke types (an input method's
/// commit), as its characters: each goes to the producer as its own key,
/// since a `key` value holds one. `None` for one character or none.
pub(crate) fn typed_characters(key_char: Option<&str>) -> Option<Vec<String>> {
    let text = key_char?;
    let characters: Vec<String> = text
        .chars()
        .filter(|c| !c.is_control())
        .map(String::from)
        .collect();
    (characters.len() > 1).then_some(characters)
}

fn is_one_printable(text: &str) -> bool {
    let mut chars = text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_control())
}

fn named(key: &str) -> Option<&'static str> {
    Some(match key {
        "enter" => "Enter",
        "tab" => "Tab",
        "space" => " ",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "escape" => "Escape",
        "insert" => "Insert",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "back" => "BrowserBack",
        "forward" => "BrowserForward",
        "cut" => "Cut",
        "copy" => "Copy",
        "paste" => "Paste",
        "new" => "New",
        "open" => "Open",
        "save" => "Save",
        "menu" => "ContextMenu",
        "print" => "PrintScreen",
        _ => return None,
    })
}

/// "f1" to "f24" as "F1" to "F24".
fn function_key(key: &str) -> Option<String> {
    let number: u32 = key.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&number).then(|| format!("F{number}"))
}

#[cfg(test)]
mod tests {
    use super::{key_value, modifier_keys, passes, typed_characters};
    use crate::embed::protocol::{modifiers, KeyAction};

    #[test]
    fn modifier_changes_are_key_downs_and_ups() {
        assert_eq!(
            modifier_keys(0, modifiers::SHIFT),
            vec![(KeyAction::Down, "Shift")]
        );
        assert_eq!(
            modifier_keys(modifiers::SHIFT | modifiers::CONTROL, modifiers::SUPER),
            vec![
                (KeyAction::Down, "Meta"),
                (KeyAction::Up, "Shift"),
                (KeyAction::Up, "Control"),
            ]
        );
        assert!(modifier_keys(modifiers::ALT, modifiers::ALT).is_empty());
    }

    #[test]
    fn shortcuts_pass_with_exactly_their_modifiers() {
        let pass = vec![
            "ctrl+l".to_owned(),
            "ctrl+shift+Tab".to_owned(),
            "super+1".to_owned(),
        ];
        assert!(passes(&pass, modifiers::CONTROL, "l"));
        assert!(passes(&pass, modifiers::CONTROL | modifiers::SHIFT, "tab"));
        assert!(passes(&pass, modifiers::SUPER, "1"));
        // Ctrl+Shift+L is the page's, and so is a plain l.
        assert!(!passes(&pass, modifiers::CONTROL | modifiers::SHIFT, "l"));
        assert!(!passes(&pass, 0, "l"));
        assert!(!passes(&pass, modifiers::CONTROL, "k"));
        assert!(!passes(&["ctrl+".to_owned()], modifiers::CONTROL, ""));
        assert!(!passes(&[], modifiers::CONTROL, "l"));
    }

    #[test]
    fn committed_text_splits_into_characters() {
        assert_eq!(
            typed_characters(Some("你好")),
            Some(vec!["你".to_owned(), "好".to_owned()])
        );
        assert_eq!(typed_characters(Some("é")), None);
        assert_eq!(typed_characters(None), None);
    }

    #[test]
    fn typed_characters_are_their_own_value() {
        assert_eq!(key_value("a", Some("a"), false), "a");
        assert_eq!(key_value("a", Some("A"), true), "A");
        assert_eq!(key_value("2", Some("@"), true), "@");
        assert_eq!(key_value("e", Some("é"), false), "é");
    }

    #[test]
    fn named_keys_take_their_w3c_names() {
        assert_eq!(key_value("enter", None, false), "Enter");
        assert_eq!(key_value("left", None, false), "ArrowLeft");
        assert_eq!(key_value("pagedown", None, false), "PageDown");
        assert_eq!(key_value("space", Some(" "), false), " ");
        assert_eq!(key_value("f5", None, false), "F5");
        assert_eq!(key_value("f25", None, false), "Unidentified");
    }

    #[test]
    fn control_keeps_the_key_character() {
        // Control-c types nothing, and is still "c" (or "C" with shift).
        assert_eq!(key_value("c", None, false), "c");
        assert_eq!(key_value("c", None, true), "C");
    }

    #[test]
    fn control_characters_fall_back_and_unknown_names_are_unidentified() {
        assert_eq!(key_value("x", Some("\u{3}"), false), "x");
        assert_eq!(
            key_value("xf86audioraisevolume", None, false),
            "Unidentified"
        );
    }
}
