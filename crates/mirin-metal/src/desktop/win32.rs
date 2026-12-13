//! Foreground-only Win32 event windows. A hidden top-level window stays alive
//! while a document is hidden and can receive Explorer restart broadcasts.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, WM_CLOSE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_POPUP,
            },
        },
    },
};

use super::DesktopError;

pub(super) mod keys;
pub(super) mod taskbar;
mod tray;

pub(super) use tray::Tray;

type Receiver = dyn Fn(u32, WPARAM, LPARAM) -> bool;
thread_local! {
    // A subclass receives only a numeric window handle. No Rust pointer
    // survives in native state, even if destruction sends more messages.
    static RECEIVERS: RefCell<BTreeMap<usize, Rc<Receiver>>> = const { RefCell::new(BTreeMap::new()) };
}

unsafe extern "system" fn receive(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // Only the owner can close a hidden event window.
    if msg == WM_CLOSE {
        return LRESULT(0);
    }
    let handled = std::panic::catch_unwind(|| {
        let callback = RECEIVERS
            .try_with(|map| map.try_borrow().ok()?.get(&(hwnd.0 as usize)).cloned())
            .ok()
            .flatten();
        callback.is_some_and(|callback| callback(msg, w, l))
    });
    if handled.unwrap_or(false) {
        return LRESULT(0);
    }
    // SAFETY: Forward the original arguments on the active subclass chain.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

// HWND is not Send or Sync. Construction and destruction run on sumi's UI thread.
struct EventWindow(HWND);

impl EventWindow {
    fn new(callback: impl Fn(u32, WPARAM, LPARAM) -> bool + 'static) -> Result<Self, DesktopError> {
        // SAFETY: STATIC is a built-in window class. No external pointers,
        // parent, or user-supplied window data are attached to this window.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        }
        .map_err(|_| DesktopError::Unavailable)?;
        let window = Self(hwnd);
        // SAFETY: This window was just created on the current thread.
        // The callback has static lifetime and no borrowed data.
        if !unsafe { SetWindowSubclass(hwnd, Some(receive), 1, 0) }.as_bool() {
            return Err(DesktopError::Unavailable);
        }
        RECEIVERS.with_borrow_mut(|map| map.insert(hwnd.0 as usize, Rc::new(callback)));
        Ok(window)
    }
}

impl Drop for EventWindow {
    fn drop(&mut self) {
        let hwnd = self.0;
        let _ = RECEIVERS.try_with(|map| map.borrow_mut().remove(&(hwnd.0 as usize)));
        // SAFETY: This is our thread's uniquely owned hidden window. Remove
        // its observer before asking Win32 to release the window itself.
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(receive), 1);
            let _ = DestroyWindow(hwnd);
        }
    }
}
