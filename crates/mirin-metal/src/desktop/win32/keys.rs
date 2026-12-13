//! Windows posts WM_HOTKEY to a hidden receiver on the existing event loop.
use super::{DesktopError, EventWindow};
use crate::{desktop::shortcuts::Chord, EventKind, NativeUiEvent};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::mpsc::Sender,
};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::WM_HOTKEY};

pub(in crate::desktop) const MODIFIERS: (u32, u32, u32) = (MOD_SHIFT.0, MOD_ALT.0, MOD_CONTROL.0);

pub(in crate::desktop) fn key_code(key: &str) -> Option<u32> {
    let code = match key.as_bytes() {
        [byte @ (b'A'..=b'Z' | b'0'..=b'9')] => return Some((*byte).into()),
        [b'F', b'1'..=b'9', ..] => {
            let number = key[1..].parse::<u16>().ok()?;
            // F12 belongs to the debugger even when it isn't running.
            if !(1..=24).contains(&number) || number == 12 {
                return None;
            }
            return Some((VK_F1.0 + number - 1).into());
        }
        _ => match key {
            "ENTER" | "RETURN" => VK_RETURN,
            "TAB" => VK_TAB,
            "SPACE" => VK_SPACE,
            "BACKSPACE" => VK_BACK,
            "ESCAPE" | "ESC" => VK_ESCAPE,
            "HOME" => VK_HOME,
            "PAGEUP" => VK_PRIOR,
            "DELETE" => VK_DELETE,
            "END" => VK_END,
            "PAGEDOWN" => VK_NEXT,
            "LEFT" => VK_LEFT,
            "RIGHT" => VK_RIGHT,
            "DOWN" => VK_DOWN,
            "UP" => VK_UP,
            _ => return None,
        },
    };
    Some(code.0.into())
}

struct Route {
    chord: Chord,
    name: String,
    events: Sender<NativeUiEvent>,
}

type Routes = Rc<RefCell<BTreeMap<i32, Route>>>;

pub(in crate::desktop) struct Handler {
    window: Rc<EventWindow>,
    next: Cell<i32>,
    routes: Routes,
}

impl Handler {
    pub(in crate::desktop) fn install() -> Result<Self, DesktopError> {
        let routes = Routes::default();
        let listeners = routes.clone();
        let window = EventWindow::new(move |message, w, l| {
            if message != WM_HOTKEY {
                return false;
            }
            let Ok(id) = i32::try_from(w.0) else {
                return false;
            };
            let listeners = listeners.borrow();
            let Some(route) = listeners.get(&id) else {
                return false;
            };
            let bits = l.0 as u32;
            if bits >> 16 != route.chord.code || bits & 0xffff != route.chord.modifiers {
                return false;
            }
            let _ = route.events.send(NativeUiEvent {
                node_id: "root".into(),
                kind: EventKind::GlobalShortcut {
                    id: route.name.clone(),
                },
                bounds: None,
            });
            true
        })?;
        Ok(Self {
            window: Rc::new(window),
            next: Cell::new(1),
            routes,
        })
    }

    pub(in crate::desktop) fn register(&self, chord: Chord) -> Result<HotKey, DesktopError> {
        let id = self.next.get();
        // Queued messages can outlive registration. Don't reuse an ID on
        // this HWND or enter the range reserved for shared libraries.
        if id > 0xbfff {
            return Err(DesktopError::Unavailable);
        }
        let modifiers = HOT_KEY_MODIFIERS(chord.modifiers) | MOD_NOREPEAT;
        // SAFETY: The hidden receiver and registration share one UI thread.
        // The validated virtual key and this ID are scoped to the receiver.
        unsafe { RegisterHotKey(Some(self.window.0), id, modifiers, chord.code) }
            .map_err(|_| DesktopError::Unavailable)?;
        self.next.set(id + 1);
        Ok(HotKey {
            window: self.window.clone(),
            routes: self.routes.clone(),
            chord,
            id,
        })
    }
}

pub(in crate::desktop) struct HotKey {
    window: Rc<EventWindow>,
    routes: Routes,
    chord: Chord,
    id: i32,
}

impl HotKey {
    pub(in crate::desktop) fn route(&self, name: String, events: Sender<NativeUiEvent>) {
        self.routes.borrow_mut().insert(
            self.id,
            Route {
                name,
                events,
                chord: self.chord,
            },
        );
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        self.routes.borrow_mut().remove(&self.id);
        // SAFETY: The receiver outlives this registration and is thread-bound.
        unsafe {
            let _ = UnregisterHotKey(Some(self.window.0), self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::SendMessageW,
    };

    #[test]
    fn receiver_routes_only_current_ids_with_matching_chords() {
        let listener = Handler::install().unwrap();
        let chord = Chord {
            modifiers: MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0,
            code: VK_F23.0.into(),
        };
        let (events, rx) = std::sync::mpsc::channel();
        // Use a private route to test dispatch without claiming system keys in CI.
        listener.routes.borrow_mut().insert(
            1,
            Route {
                name: "test".into(),
                chord,
                events,
            },
        );
        let send = |id, code, modifiers| {
            let data = (code << 16) | modifiers;
            // SAFETY: Synchronous local messages to our live receiver.
            unsafe {
                SendMessageW(
                    listener.window.0,
                    WM_HOTKEY,
                    Some(WPARAM(id)),
                    Some(LPARAM(data as isize)),
                );
            }
        };
        send(2, chord.code, chord.modifiers);
        send(1, chord.code + 1, chord.modifiers);
        send(1, chord.code, MOD_CONTROL.0);
        send(1, chord.code, chord.modifiers);
        listener.routes.borrow_mut().clear();
        send(1, chord.code, chord.modifiers);
        assert!(matches!(rx.try_recv().unwrap().kind, EventKind::GlobalShortcut{id} if id=="test"));
        assert!(rx.try_recv().is_err());
    }
}
