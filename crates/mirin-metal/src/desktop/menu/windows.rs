//! A regular host window owns its Win32 menu. Rebuild off-window so a
//! failed replacement leaves the previous menu and command table intact.
use std::{cell::RefCell, collections::HashMap, sync::mpsc::Sender};

use super::{DesktopError, Group, Item};
use crate::{window::RootView, EventKind, NativeUiEvent};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{AsyncApp, WindowHandle};
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                AppendMenuW, CreateMenu, CreatePopupMenu, DestroyMenu, DrawMenuBar, GetMenu,
                SetMenu, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
                WM_COMMAND, WM_NCDESTROY,
            },
        },
    },
};

struct Menu(HMENU);

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: This guard owns a detached menu and its attached submenus.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

struct Commands {
    revision: u64,
    events: Sender<NativeUiEvent>,
    ids: Vec<Option<String>>,
    handle: HMENU,
}

thread_local! {
    static WINDOWS: RefCell<HashMap<usize,Commands>> = RefCell::default();
}

fn label(text: &str) -> String {
    // Ampersands in user labels are literal, never mnemonic markers.
    text.replace('&', "&&")
}

fn build(groups: Vec<Group>) -> windows::core::Result<(Menu, Vec<Option<String>>)> {
    let mut ids = Vec::new();
    // SAFETY: All labels are copied by AppendMenuW. A popup is transferred
    // into its parent only on success. IDs are bounded by menu::valid.
    unsafe {
        let menu = Menu(CreateMenu()?);
        for group in groups {
            let popup = Menu(CreatePopupMenu()?);
            for item in group.items {
                match item {
                    Item::Separator {} => AppendMenuW(popup.0, MF_SEPARATOR, 0, PCWSTR::null())?,
                    Item::Command {
                        id,
                        label: name,
                        shortcut,
                        checked,
                        disabled,
                    } => {
                        let mut name = label(&name);
                        if !shortcut.is_empty() {
                            name.push('\t');
                            name.push_str(&shortcut.replacen("Cmd+", "Ctrl+", 1));
                        }
                        let mut flags = MF_STRING;
                        if checked {
                            flags |= MF_CHECKED
                        }
                        if disabled {
                            flags |= MF_GRAYED
                        }
                        ids.push((!disabled).then_some(id));
                        AppendMenuW(popup.0, flags, ids.len(), &HSTRING::from(name))?;
                    }
                }
            }
            AppendMenuW(
                menu.0,
                MF_POPUP,
                popup.0 .0 as usize,
                &HSTRING::from(label(&group.label)),
            )?;
            std::mem::forget(popup);
        }
        Ok((menu, ids))
    }
}

pub(super) fn set(
    revision: u64,
    groups: Vec<Group>,
    events: Sender<NativeUiEvent>,
    window: WindowHandle<RootView>,
    cx: &mut AsyncApp,
) -> Result<(), DesktopError> {
    let hwnd = window
        .update(cx, |_, window, _| {
            match HasWindowHandle::window_handle(window).ok()?.as_raw() {
                RawWindowHandle::Win32(raw) => Some(HWND(raw.hwnd.get() as *mut _)),
                _ => None,
            }
        })
        .ok()
        .flatten()
        .ok_or(DesktopError::Unavailable)?;
    let key = hwnd.0 as usize;
    let old = WINDOWS.with_borrow(|table| table.get(&key).map(|commands| commands.handle));
    let next = if groups.is_empty() {
        None
    } else {
        Some(build(groups).map_err(|_| DesktopError::Failed)?)
    };
    // SAFETY: This is our live window on its UI thread. Refuse to replace
    // foreign menus. SetMenu takes ownership of a menu only on success.
    // We release the sumi borrow above because SetMenu can dispatch WM_SIZE.
    unsafe {
        if GetMenu(hwnd) != old.unwrap_or_default() {
            return Err(DesktopError::Unavailable);
        }
        if old.is_none() && !SetWindowSubclass(hwnd, Some(observe), 2, 0).as_bool() {
            return Err(DesktopError::Failed);
        }
        if SetMenu(hwnd, next.as_ref().map(|(bar, _)| bar.0)).is_err() {
            if old.is_none() {
                let _ = RemoveWindowSubclass(hwnd, Some(observe), 2);
            }
            return Err(DesktopError::Failed);
        }
        if let Some((bar, ids)) = next {
            let entry = Commands {
                revision,
                events,
                ids,
                handle: bar.0,
            };
            std::mem::forget(bar);
            WINDOWS.with_borrow_mut(|table| table.insert(key, entry));
        } else {
            WINDOWS.with_borrow_mut(|table| table.remove(&key));
            let _ = RemoveWindowSubclass(hwnd, Some(observe), 2);
        }
        if let Some(detached) = old {
            drop(Menu(detached));
        }
        let _ = DrawMenuBar(hwnd);
    }
    Ok(())
}

unsafe extern "system" fn observe(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    subclass: usize,
    _: usize,
) -> LRESULT {
    let handled = std::panic::catch_unwind(|| {
        let key = hwnd.0 as usize;
        if msg == WM_NCDESTROY {
            // Win32 destroys the attached menu along with the HWND.
            let _ = WINDOWS.try_with(|table| table.borrow_mut().remove(&key));
            // SAFETY: The final callback removes only this subclass.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(observe), subclass);
            }
        }
        if msg != WM_COMMAND || l.0 != 0 || w.0 >> 16 != 0 {
            return None;
        }
        WINDOWS.with_borrow(|table| {
            let entry = table.get(&key)?;
            let id = entry.ids.get(w.0.checked_sub(1)?)?.as_ref()?;
            let _ = entry.events.send(NativeUiEvent {
                kind: EventKind::ApplicationMenu {
                    revision: entry.revision,
                    id: id.clone(),
                },
                node_id: "root".into(),
                bounds: None,
            });
            Some(())
        })
    });
    if matches!(handled, Ok(Some(()))) {
        return LRESULT(0);
    }
    // SAFETY: Forward original message arguments down the subclass chain.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}
