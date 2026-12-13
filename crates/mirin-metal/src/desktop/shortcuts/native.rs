//! Transactional hot key replacement on platforms with explicit triggers.

use std::collections::HashMap;

use super::{BoundShortcut, DesktopError, HashSet, NativeUiEvent, Payload, Sender, Shortcut};

#[cfg(target_os = "macos")]
#[path = "macos/carbon.rs"]
mod platform;
#[cfg(target_os = "windows")]
use crate::desktop::win32::keys as platform;

pub(super) struct Listener {
    // Release the keys before removing their event handler.
    keys: HashMap<Chord, platform::HotKey>,
    handler: platform::Handler,
}

pub(super) fn replace(
    session: &mut Option<Listener>,
    keys: Vec<Shortcut>,
    events: Sender<NativeUiEvent>,
) -> Result<Payload, DesktopError> {
    if keys.is_empty() {
        *session = None;
        return Ok(Payload::Shortcuts(Vec::new()));
    }
    let mut requested = HashSet::new();
    let mut bindings = Vec::with_capacity(keys.len());
    for key in keys {
        let trigger = key.trigger.ok_or(DesktopError::Invalid)?;
        let chord = parse(&trigger).ok_or(DesktopError::Invalid)?;
        if !requested.insert(chord) {
            return Err(DesktopError::Invalid);
        }
        bindings.push((
            chord,
            BoundShortcut {
                id: key.id,
                trigger,
            },
        ));
    }

    // Reserve only new chords, retaining all existing ones until every
    // registration succeeds. Dropping a partial set rolls back a conflict.
    let mut initial = None;
    let listener = if let Some(existing) = session {
        existing
    } else {
        initial.insert(Listener {
            keys: HashMap::new(),
            handler: platform::Handler::install()?,
        })
    };
    let mut added = HashMap::new();
    for (chord, _) in &bindings {
        if !listener.keys.contains_key(chord) {
            added.insert(*chord, listener.handler.register(*chord)?);
        }
    }
    listener.keys.extend(added);
    listener.keys.retain(|chord, _| requested.contains(chord));
    let mut bound = Vec::with_capacity(bindings.len());
    for (chord, binding) in bindings {
        listener.keys[&chord].route(binding.id.clone(), events.clone());
        bound.push(binding);
    }
    if initial.is_some() {
        *session = initial;
    }
    Ok(Payload::Shortcuts(bound))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(in crate::desktop) struct Chord {
    pub(in crate::desktop) modifiers: u32,
    pub(in crate::desktop) code: u32,
}

fn parse(trigger: &str) -> Option<Chord> {
    // HIToolbox/Events.h modifier bits.
    #[cfg(target_os = "macos")]
    const CMD: u32 = 1 << 8;
    #[cfg(target_os = "macos")]
    let (shift, alt, ctrl) = (1 << 9, 1 << 11, 1 << 12);
    #[cfg(target_os = "windows")]
    let (shift, alt, ctrl) = platform::MODIFIERS;
    if trigger.len() > 64 || !trigger.is_ascii() {
        return None;
    }
    let trigger = trigger.to_ascii_uppercase();
    let mut parts = trigger.split('+').map(str::trim);
    let key = parts.next_back()?;
    let mut modifiers = 0;
    for part in parts {
        let bit = match part {
            "CTRL" | "CONTROL" => ctrl,
            "ALT" | "OPTION" => alt,
            #[cfg(target_os = "macos")]
            "CMD" | "COMMAND" | "SUPER" | "LOGO" | "META" => CMD,
            "SHIFT" => shift,
            _ => return None,
        };
        if modifiers & bit != 0 {
            return None;
        }
        modifiers |= bit;
    }
    // Never capture ordinary typing globally, even with Shift.
    if modifiers & !shift == 0 {
        return None;
    }
    Some(Chord {
        modifiers,
        code: key_code(key)?,
    })
}

#[cfg(target_os = "windows")]
use platform::key_code;

// HIToolbox/Events.h addresses the physical US ANSI key positions.
#[cfg(target_os = "macos")]
fn key_code(key: &str) -> Option<u32> {
    const LETTERS: [u32; 26] = [
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F,
        0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
    ];
    const DIGITS: [u32; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const FUNCTION: [u32; 20] = [
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71,
        0x6A, 0x40, 0x4F, 0x50, 0x5A,
    ];
    match key.as_bytes() {
        [c @ b'A'..=b'Z'] => return Some(LETTERS[(c - b'A') as usize]),
        [c @ b'0'..=b'9'] => return Some(DIGITS[(c - b'0') as usize]),
        [b'F', b'1'..=b'9', ..] => {
            let number: usize = key[1..].parse().ok()?;
            return FUNCTION.get(number - 1).copied();
        }
        _ => {}
    }
    Some(match key {
        "ENTER" | "RETURN" => 0x24,
        "TAB" => 0x30,
        "SPACE" => 0x31,
        "BACKSPACE" => 0x33,
        "ESCAPE" | "ESC" => 0x35,
        "HOME" => 0x73,
        "PAGEUP" => 0x74,
        "DELETE" => 0x75,
        "END" => 0x77,
        "PAGEDOWN" => 0x79,
        "LEFT" => 0x7B,
        "RIGHT" => 0x7C,
        "DOWN" => 0x7D,
        "UP" => 0x7E,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn accepts_ansi_positions_and_modifier_aliases() {
        assert_eq!(
            parse("SHIFT + SUPER + k"),
            Some(Chord {
                modifiers: 0x300,
                code: 0x28
            })
        );
        assert_eq!(parse("ctrl+ALT+Enter"), parse("option+control+return"));
        assert_eq!(parse("Ctrl+0").unwrap().code, 0x1D);
        assert_eq!(parse("Alt+F20").unwrap().code, 0x5A);
        assert_eq!(parse("Alt+F21"), None);
        assert_eq!(parse("Cmd+Down").unwrap().code, 0x7D);
        assert_eq!(parse("Cmd+F").unwrap().code, 0x03);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn accepts_windows_chords_and_skips_reserved_keys() {
        assert_eq!(parse("Shift+Alt+k"), parse("OPTION+SHIFT+K"));
        assert_eq!(parse("Ctrl+K").unwrap().code, u32::from(b'K'));
        assert_eq!(parse("Alt+F24").unwrap().code, 0x87);
        assert_eq!(parse("CTRL+Delete").unwrap().code, 0x2e);
        assert!(parse("Ctrl+F12").is_none());
        assert!(parse("Win+A").is_none());
        assert!(parse("Super+Alt+A").is_none());
    }

    #[test]
    fn rejects_plain_typing_and_ambiguous_chords() {
        for bad in [
            "A",
            "Shift+1",
            "Space",
            "Ctrl++x",
            "ctrl+",
            "cmd+command+X",
            "Ctrl+F00",
            "Alt+F01",
            "Alt+F25",
            "Alt+F1a",
            "Alt+ß",
            "Meta+Tab+K",
            "Ctrl+Shift",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn validates_the_whole_set_before_touching_the_system() {
        let make = |id: &str, trigger: Option<&str>| Shortcut {
            id: id.into(),
            description: "Test".into(),
            trigger: trigger.map(String::from),
        };
        let (tx, _) = std::sync::mpsc::channel();
        for invalid in [None, Some("Shift+a"), Some("SHIFT+control+k")] {
            let keys = vec![make("one", Some("Ctrl+Shift+K")), make("two", invalid)];
            assert_eq!(
                replace(&mut None, keys, tx.clone()),
                Err(DesktopError::Invalid)
            );
        }
    }
}
