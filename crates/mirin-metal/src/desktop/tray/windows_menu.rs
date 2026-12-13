//! Context menu for a version 4 notification-area icon.
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW,
            SetForegroundWindow, TrackPopupMenu, HMENU, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD,
            TPM_RIGHTBUTTON, WM_NULL,
        },
    },
};

use super::{command, EventKind};

struct Popup(HMENU);

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: This popup was never attached to a window or a parent menu.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

fn anchor(coords: WPARAM) -> POINT {
    POINT {
        x: coords.0 as i16 as i32,
        y: (coords.0 >> 16) as i16 as i32,
    }
}

pub(in crate::desktop) fn popup(hwnd: HWND, coords: WPARAM) -> Option<EventKind> {
    let mut point = anchor(coords);
    // SAFETY: The owner is this thread's live tray receiver. The menu owns
    // only static strings and numeric IDs. TrackPopupMenu runs synchronously
    // and returns the command directly, including zero for cancellation.
    unsafe {
        if point.x == -1 && point.y == -1 {
            GetCursorPos(&mut point).ok()?;
        }
        let menu = Popup(CreatePopupMenu().ok()?);
        AppendMenuW(menu.0, MF_STRING, 1, w!("Show")).ok()?;
        AppendMenuW(menu.0, MF_STRING, 2, w!("Quit")).ok()?;
        // Explorer requires the owner in the foreground to dismiss the menu
        // on an outside click, then a posted message after tracking returns.
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu.0,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        command(choice.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchor_preserves_negative_monitor_coordinates() {
        let pos = anchor(WPARAM(0xffe0_fffc));
        assert_eq!((pos.x, pos.y), (-4, -32));
    }
}
