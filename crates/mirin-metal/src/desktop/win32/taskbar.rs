//! Observe the shell's TaskbarButtonCreated before using ITaskbarList3.
//! Windows can create a new button for the same HWND after Explorer restarts.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, collections::BTreeMap};
use sumi::{AsyncApp, WindowHandle};
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::{
            Shell::{
                DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass,
                TaskbarList, TBPF_NOPROGRESS, TBPF_NORMAL,
            },
            WindowsAndMessaging::{RegisterWindowMessageW, WM_NCDESTROY},
        },
    },
};

use super::DesktopError;
use crate::{desktop::Payload, window::RootView};

#[derive(Default)]
struct Button {
    ready: bool,
    value: Option<f64>,
}

thread_local! {
    static BUTTONS: RefCell<BTreeMap<usize, Button>> = const { RefCell::new(BTreeMap::new()) };
}

fn handle(window: &sumi::Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(raw) => Some(HWND(raw.hwnd.get() as *mut _)),
        _ => None,
    }
}

pub(crate) fn watch_taskbar(window: &sumi::Window) {
    if let Some(hwnd) = handle(window) {
        watch(hwnd);
    }
}

fn watch(hwnd: HWND) {
    // SAFETY: The message name has static storage. This HWND is owned by
    // the UI thread and the callback takes a numeric message ID only.
    let message = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
    if message == 0 {
        return;
    }
    // SAFETY: The subscription is removed on this HWND's WM_NCDESTROY.
    if unsafe { SetWindowSubclass(hwnd, Some(observe), 1, message as usize) }.as_bool() {
        BUTTONS.with_borrow_mut(|map| map.insert(hwnd.0 as usize, Button::default()));
    }
}

unsafe extern "system" fn observe(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    created: usize,
) -> LRESULT {
    let _ = std::panic::catch_unwind(|| {
        if msg == WM_NCDESTROY {
            let _ = BUTTONS.try_with(|map| map.borrow_mut().remove(&(hwnd.0 as usize)));
            // SAFETY: This is the final notification for our own subclass.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(observe), id);
            }
        } else if msg as usize == created {
            let progress = BUTTONS.with_borrow_mut(|map| {
                let button = map.get_mut(&(hwnd.0 as usize))?;
                button.ready = true;
                button.value
            });
            if let Some(value) = progress {
                let _ = apply(hwnd, Some(value));
            }
        }
    });
    // SAFETY: This observer never consumes sumi's messages.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

pub(in crate::desktop) fn set(
    window: Option<WindowHandle<RootView>>,
    value: Option<f64>,
    cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    let hwnd = window
        .ok_or(DesktopError::Unavailable)?
        .update(cx, |_, window, _| handle(window))
        .map_err(|_| DesktopError::Unavailable)?
        .ok_or(DesktopError::Unavailable)?;
    command(hwnd, value)?;
    Ok(Payload::Done)
}

fn command(hwnd: HWND, value: Option<f64>) -> Result<(), DesktopError> {
    let ready = BUTTONS.with_borrow_mut(|map| {
        let button = map
            .get_mut(&(hwnd.0 as usize))
            .ok_or(DesktopError::Unavailable)?;
        button.value = value;
        Ok(button.ready)
    })?;
    if ready {
        apply(hwnd, value)?;
    }
    Ok(())
}

fn apply(hwnd: HWND, value: Option<f64>) -> Result<(), DesktopError> {
    // SAFETY: sumi runs OleInitialize on the UI thread. Each call uses an
    // active taskbar button and a local COM reference released on that thread.
    unsafe {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            .map_err(|_| DesktopError::Unavailable)?;
        list.HrInit().map_err(|_| DesktopError::Unavailable)?;
        if let Some(value) = value {
            list.SetProgressState(hwnd, TBPF_NORMAL)
                .map_err(|_| DesktopError::Failed)?;
            list.SetProgressValue(hwnd, (value * 10_000.).round() as u64, 10_000)
        } else {
            list.SetProgressState(hwnd, TBPF_NOPROGRESS)
        }
    }
    .map_err(|_| DesktopError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_defers_early_progress_and_tears_down_with_its_window() {
        let window = super::super::EventWindow::new(|_, _, _| false).unwrap();
        let hwnd = window.0;
        watch(hwnd);
        command(hwnd, Some(0.7)).unwrap();
        BUTTONS.with_borrow(|map| {
            let state = &map[&(hwnd.0 as usize)];
            assert!(!state.ready);
            assert_eq!(state.value, Some(0.7));
        });
        command(hwnd, None).unwrap();
        drop(window);
        assert_eq!(command(hwnd, Some(0.1)), Err(DesktopError::Unavailable));
    }
}
