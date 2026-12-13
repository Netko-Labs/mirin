//! One notification-area icon per host. Explorer may recreate the taskbar.
use super::{DesktopError, EventWindow};
use crate::{
    desktop::tray::{emit, windows_menu, TrayOptions},
    EventKind, NativeUiEvent,
};
use std::{cell::Cell, future::Future, rc::Rc, sync::mpsc::Sender};
use windows::{
    core::w,
    Win32::{
        Foundation::HWND,
        UI::{
            Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD,
                NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NINF_KEY, NIN_SELECT, NOTIFYICONDATAW,
                NOTIFYICONDATAW_0, NOTIFYICON_VERSION_4,
            },
            WindowsAndMessaging::{
                LoadIconW, RegisterWindowMessageW, IDI_APPLICATION, IDI_ERROR, IDI_INFORMATION,
                IDI_QUESTION, IDI_SHIELD, IDI_WARNING, WM_APP, WM_CONTEXTMENU,
            },
        },
    },
};

const ACTIVATED: u32 = WM_APP + 1;
const ICON: u32 = 1;
const KEY_SELECT: u32 = NIN_SELECT | NINF_KEY;

fn tooltip(label: &str) -> [u16; 128] {
    let mut tip = [0; 128];
    let mut len = 0;
    for ch in label.chars() {
        if len + ch.len_utf16() >= tip.len() {
            break;
        }
        len += ch.encode_utf16(&mut tip[len..]).len();
    }
    tip
}

fn data(hwnd: HWND, entry: TrayOptions) -> Result<NOTIFYICONDATAW, DesktopError> {
    let resource = match entry.icon.as_str() {
        "error" => IDI_ERROR,
        "information" => IDI_INFORMATION,
        "question" => IDI_QUESTION,
        "shield" => IDI_SHIELD,
        "warning" => IDI_WARNING,
        _ => IDI_APPLICATION,
    };
    // SAFETY: These are system-owned shared icons. They remain valid
    // throughout the registration and must not be destroyed by the caller.
    let icon = unsafe { LoadIconW(None, resource) }.map_err(|_| DesktopError::Unavailable)?;
    let label = if entry.tooltip.is_empty() {
        &entry.title
    } else {
        &entry.tooltip
    };
    Ok(NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: ACTIVATED,
        hIcon: icon,
        szTip: tooltip(label),
        Anonymous: NOTIFYICONDATAW_0 {
            uVersion: NOTIFYICON_VERSION_4,
        },
        ..Default::default()
    })
}

fn add(item: &NOTIFYICONDATAW) -> Result<(), DesktopError> {
    // SAFETY: The fully initialized structure references our live window
    // and shared icon. Explorer copies the contents during each call.
    unsafe {
        if !Shell_NotifyIconW(NIM_ADD, item).as_bool() {
            return Err(DesktopError::Unavailable);
        }
        if !Shell_NotifyIconW(NIM_SETVERSION, item).as_bool() {
            let _ = Shell_NotifyIconW(NIM_DELETE, item);
            return Err(DesktopError::Failed);
        }
    }
    Ok(())
}

struct Registration {
    window: EventWindow,
    current: Rc<Cell<Option<NOTIFYICONDATAW>>>,
    menu: Rc<Cell<bool>>,
}

impl Registration {
    fn new(events: Sender<NativeUiEvent>) -> Result<Self, DesktopError> {
        let current = Rc::new(Cell::new(None));
        let shown = current.clone();
        let menu = Rc::new(Cell::new(false));
        let enabled = menu.clone();
        let tracking = Cell::new(false);
        // SAFETY: Register a static name broadcast by a new Explorer instance.
        let recreated = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        if recreated == 0 {
            return Err(DesktopError::Unavailable);
        }
        let window = EventWindow::new(move |msg, w, l| {
            let Some(item) = shown.get() else {
                return false;
            };
            if msg == recreated {
                let _ = add(&item);
                return true;
            }
            // With version 4, the high word holds the icon ID and the low
            // word selects either mouse or keyboard activation.
            let bits = l.0 as u32;
            if msg != ACTIVATED || bits >> 16 != ICON {
                return false;
            }
            match bits & 0xffff {
                NIN_SELECT | KEY_SELECT => emit(&events, EventKind::Tray),
                WM_CONTEXTMENU if enabled.get() && !tracking.replace(true) => {
                    let selected = windows_menu::popup(item.hWnd, w);
                    tracking.set(false);
                    // A nested menu loop can hide or remove the icon.
                    if let Some(kind) = selected.filter(|_| enabled.get() && shown.get().is_some())
                    {
                        emit(&events, kind);
                    }
                }
                _ => return false,
            }
            true
        })?;
        Ok(Self {
            window,
            current,
            menu,
        })
    }

    fn update(&self, entry: TrayOptions) -> Result<(), DesktopError> {
        let menu = entry.menu;
        let item = data(self.window.0, entry)?;
        // SAFETY: The registration owns the referenced callback window.
        // Re-add if Explorer restarted before its broadcast was delivered.
        if self.current.get().is_none()
            || !unsafe { Shell_NotifyIconW(NIM_MODIFY, &item) }.as_bool()
        {
            add(&item)?;
        }
        self.current.set(Some(item));
        self.menu.set(menu);
        Ok(())
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(item) = self.current.take() {
            // SAFETY: Remove our own entry before its window is destroyed.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &item);
            }
        }
    }
}

#[derive(Default)]
pub(in crate::desktop) struct Tray {
    item: Option<Registration>,
}

impl Tray {
    pub(in crate::desktop) fn set(
        &mut self,
        entry: Option<TrayOptions>,
        events: Sender<NativeUiEvent>,
    ) -> impl Future<Output = Result<(), DesktopError>> + 'static {
        std::future::ready(match entry {
            None => {
                self.item = None;
                Ok(())
            }
            Some(entry) => match &self.item {
                Some(item) => item.update(entry),
                None => Registration::new(events).and_then(|item| {
                    item.update(entry)?;
                    self.item = Some(item);
                    Ok(())
                }),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{Foundation::LPARAM, UI::WindowsAndMessaging::SendMessageW};

    #[test]
    fn truncation_ends_on_a_character_and_always_terminates() {
        let too_wide = tooltip(&format!("{}🚀", "x".repeat(126)));
        assert_eq!(&too_wide[126..], &[0, 0]);
        let fits = tooltip(&format!("{}🚀", "x".repeat(125)));
        assert!(String::from_utf16(&fits[..127]).unwrap().ends_with('🚀'));
        assert_eq!(fits[127], 0);
    }

    #[test]
    fn activation_uses_the_current_icon_and_ignores_unrelated_messages() {
        let (events, rx) = std::sync::mpsc::channel();
        let registration = Registration::new(events).unwrap();
        let hwnd = registration.window.0;
        // Route local messages through an actual hidden HWND. No tray entry
        // is advertised to the person running the test.
        let send = |icon: u32, kind: u32| {
            // SAFETY: Pass only numeric callback data to our own receiver.
            unsafe {
                SendMessageW(
                    hwnd,
                    ACTIVATED,
                    None,
                    Some(LPARAM(((icon << 16) | kind) as isize)),
                );
            }
        };
        send(ICON, NIN_SELECT);
        registration.current.set(Some(
            data(
                hwnd,
                TrayOptions {
                    title: "Test".into(),
                    icon: "fallback".into(),
                    tooltip: String::new(),
                    menu: false,
                },
            )
            .unwrap(),
        ));
        send(2, NIN_SELECT);
        send(ICON, 0);
        send(ICON, WM_CONTEXTMENU);
        send(ICON, NIN_SELECT);
        send(ICON, KEY_SELECT);
        registration.current.take();
        send(ICON, NIN_SELECT);
        assert_eq!(
            rx.try_iter()
                .filter(|ev| ev.kind == EventKind::Tray)
                .count(),
            2
        );
    }
}
