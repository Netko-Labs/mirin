//! Each host owns its shortcut registrations until replacement or teardown.

use std::{collections::HashSet, sync::mpsc::Sender};

use serde::Deserialize;
use sumi::AsyncApp;

use super::{DesktopError, NativeUiEvent, Payload};

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native;
#[cfg(target_os = "windows")]
pub(super) use native::Chord;
#[cfg(target_os = "linux")]
mod portal;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shortcut {
    id: String,
    description: String,
    #[serde(default, deserialize_with = "trigger")]
    trigger: Option<String>,
}

// A missing preference lets the Linux user pick. An explicit null is malformed.
fn trigger<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

pub(super) fn valid(keys: &[Shortcut]) -> bool {
    let mut ids = HashSet::new();
    let nonblank = |s: &str| !s.trim().is_empty() && !s.contains(char::is_control);
    keys.len() <= 64
        && keys.iter().all(|k| {
            (1..=64).contains(&k.id.len())
                && k.id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                && ids.insert(&k.id)
                && nonblank(&k.description)
                && k.trigger.as_deref().is_none_or(nonblank)
        })
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(super) struct BoundShortcut {
    id: String,
    trigger: String,
}

#[derive(Default)]
pub(super) struct Shortcuts {
    #[cfg(target_os = "linux")]
    session: Option<portal::Listener>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    session: Option<native::Listener>,
}

impl Shortcuts {
    pub(super) fn set(
        &mut self,
        keys: Vec<Shortcut>,
        events: Sender<NativeUiEvent>,
        cx: &AsyncApp,
        answer: impl FnOnce(Result<Payload, DesktopError>) + 'static,
    ) {
        #[cfg(target_os = "linux")]
        {
            self.session = Some(portal::listen(
                self.session.take(),
                keys,
                events,
                cx,
                answer,
            ));
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let _ = cx;
            answer(native::replace(&mut self.session, keys, events));
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = (keys, events, cx);
            answer(Err(DesktopError::Unsupported));
        }
    }
}
