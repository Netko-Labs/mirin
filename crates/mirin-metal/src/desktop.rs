//! Desktop services run on the same foreground executor as the window.
//! Requests stay in the driver's stream, including during startup and hides.

mod activity;
mod clipboard;
#[cfg(not(target_os = "linux"))]
mod dialog;
mod display;
#[cfg(target_os = "macos")]
mod dock;
#[cfg(target_os = "linux")]
mod idle;
#[cfg(target_os = "linux")]
mod launcher;
#[cfg(target_os = "linux")]
mod linux;
mod menu;
mod notify;
mod placement;
mod popup_menu;
#[cfg(target_os = "macos")]
pub(crate) use placement::appkit_window;
mod prompts;
mod signals;
pub(crate) use signals::observe;
#[cfg(target_os = "linux")]
mod screenshot;
#[cfg(target_os = "macos")]
#[path = "desktop/screenshot/macos.rs"]
mod screenshot;
mod sharing;
mod shell;
mod shortcuts;
mod tray;
#[cfg(target_os = "windows")]
mod win32;
mod wire;
pub(crate) use wire::valid_path;

#[cfg(target_os = "windows")]
pub(crate) use win32::taskbar::watch_taskbar;

use std::sync::mpsc::Sender;
use sumi::{AsyncApp, PowerMode, WindowHandle};

use crate::window::RootView;
use crate::{EventKind, NativeUiEvent};

use wire::{DesktopError, Operation, Payload};
pub use wire::{DesktopReply, DesktopRequest};

#[derive(Default)]
pub(crate) struct Desktop {
    pub(crate) surface: bool,
    picker_open: std::rc::Rc<std::cell::Cell<bool>>,
    // The request belongs to the host and survives a deferred window hide.
    #[cfg(not(target_os = "linux"))]
    idle_guard: Option<sumi::ActivityGuard>,
    #[cfg(target_os = "linux")]
    idle: idle::Idle,
    sharing: sharing::Sharing,
    notifications: notify::Notifications,
    tray: tray::Tray,
    menu: menu::ApplicationMenu,
    shortcuts: shortcuts::Shortcuts,
    #[cfg(target_os = "linux")]
    launcher: launcher::Launcher,
    #[cfg(target_os = "macos")]
    dock: dock::Progress,
    #[cfg(target_os = "macos")]
    popups: popup_menu::PopupMenus,
}

impl Desktop {
    pub(crate) async fn dispatch(
        &mut self,
        request: DesktopRequest,
        window: Option<WindowHandle<RootView>>,
        events: Sender<NativeUiEvent>,
        cx: &mut AsyncApp,
    ) {
        let replies = events.clone();
        let answer = move |result| {
            let _ = replies.send(NativeUiEvent {
                node_id: "root".into(),
                kind: EventKind::Desktop(DesktopReply::new(request.id, result)),
                bounds: None,
            });
        };
        let op = match request.op {
            Ok(op) => op,
            Err(error) => return answer(Err(error)),
        };
        // Prompts and external applications can wait for user input. Complete
        // them independently so an open picker never stalls other requests.
        let reveal = matches!(op, Operation::RevealPath { .. });
        let actionable = matches!(op, Operation::NotifyAction { .. });
        let result = match op {
            #[cfg(target_os = "linux")]
            Operation::SetProgress { .. } | Operation::SetBadge { .. } => {
                let progress = self.launcher.set(match op {
                    Operation::SetProgress { value } => launcher::Indicator::Progress(value),
                    Operation::SetBadge { count } => launcher::Indicator::Badge(count),
                    _ => unreachable!(),
                });
                cx.spawn(async move |_| answer(progress.await.map(|_| Payload::Done)))
                    .detach();
                return;
            }
            #[cfg(target_os = "macos")]
            Operation::SetProgress { value } => self.dock.set(value).map(|_| Payload::Done),
            #[cfg(target_os = "windows")]
            Operation::SetProgress { value } => win32::taskbar::set(window, value, cx),
            #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
            Operation::SetProgress { .. } => Err(DesktopError::Unsupported),
            #[cfg(target_os = "macos")]
            Operation::SetBadge { count } => dock::badge(count).map(|_| Payload::Done),
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Operation::SetBadge { .. } => Err(DesktopError::Unsupported),
            Operation::ShareWindow {}
            | Operation::ShareFrame { .. }
            | Operation::StopSharing { .. } => {
                let sharing = self.sharing.clone();
                let busy = self.picker_open.clone();
                cx.spawn(async move |cx| answer(sharing.run(op, request.id, busy, cx).await))
                    .detach();
                return;
            }
            Operation::SetTray { tray } => {
                let set = self.tray.set(tray, events);
                cx.spawn(async move |_| {
                    answer(set.await.map(|_| Payload::Done));
                })
                .detach();
                return;
            }
            Operation::SetApplicationMenu { menus } => self
                .menu
                .set(
                    request.id,
                    menus,
                    events,
                    window.filter(|_| !self.surface),
                    cx,
                )
                .map(|_| Payload::Done),
            #[cfg(target_os = "macos")]
            Operation::PopupMenu { menu, items, at } => {
                let Some(window) = window else {
                    return answer(Err(DesktopError::Unavailable));
                };
                match self.popups.show(menu, &items, at, window, cx) {
                    Ok(closed) => {
                        cx.spawn(async move |_| answer(Ok(closed.await))).detach();
                        return;
                    }
                    Err(error) => Err(error),
                }
            }
            #[cfg(target_os = "macos")]
            Operation::UpdatePopupMenu { menu, items } => self.popups.update(menu, &items),
            #[cfg(target_os = "macos")]
            Operation::ClosePopupMenu { menu } => self.popups.close(menu),
            #[cfg(not(target_os = "macos"))]
            Operation::PopupMenu { .. }
            | Operation::UpdatePopupMenu { .. }
            | Operation::ClosePopupMenu { .. } => Err(DesktopError::Unsupported),
            Operation::SetGlobalShortcuts { shortcuts } => {
                self.shortcuts.set(shortcuts, events, cx, answer);
                return;
            }
            Operation::Confirm { .. }
            | Operation::OpenDialog { .. }
            | Operation::SaveDialog { .. }
                if self.surface || window.is_none() =>
            {
                Err(DesktopError::Unavailable)
            }
            Operation::Confirm { .. }
            | Operation::OpenDialog { .. }
            | Operation::SaveDialog { .. }
            | Operation::CaptureScreenshot {} => {
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                if matches!(op, Operation::CaptureScreenshot {}) {
                    return answer(Err(DesktopError::Unsupported));
                }
                let busy = self.picker_open.clone();
                if busy.replace(true) {
                    return answer(Err(DesktopError::Unavailable));
                }
                cx.spawn(async move |cx| {
                    let result = prompts::run(op, window, cx).await;
                    busy.set(false);
                    answer(result);
                })
                .detach();
                return;
            }
            Operation::NotifyAction { title, body } | Operation::Notify { title, body } => {
                let notifications = self.notifications.clone();
                cx.spawn(async move |cx| {
                    answer(
                        notifications
                            .send(request.id, title, body, actionable.then_some(events), cx)
                            .await
                            .map(|_| Payload::Done),
                    );
                })
                .detach();
                return;
            }
            Operation::OpenExternal { url } => {
                cx.spawn(async move |cx| {
                    answer(shell::external(url, cx).await.map(|_| Payload::Done));
                })
                .detach();
                return;
            }
            Operation::OpenPath { path } | Operation::RevealPath { path } => {
                cx.spawn(async move |cx| {
                    answer(shell::path(path, reveal, cx).await.map(|_| Payload::Done));
                })
                .detach();
                return;
            }
            Operation::ReadHtml {}
            | Operation::WriteHtml { .. }
            | Operation::ReadImage {}
            | Operation::WriteImage { .. } => clipboard::run(op, window, cx).await,
            Operation::ReadText {} => clipboard::read_text(cx).await,
            Operation::WriteText { text } => clipboard::write_text(text, cx).await,
            Operation::Displays {} => {
                let current = window.and_then(|handle| {
                    handle
                        .update(cx, |_, window, app| {
                            window.display(app).map(|d| (d.id(), window.scale_factor()))
                        })
                        .ok()
                        .flatten()
                });
                cx.update(|app| display::displays(app, current))
            }
            Operation::WindowBounds {}
            | Operation::SetWindowBounds { .. }
            | Operation::SetAlwaysOnTop { .. } => {
                placement::run(op, window.filter(|_| !self.surface), cx).await
            }
            Operation::IdleSeconds {} => {
                let sample = cx
                    .background_executor()
                    .spawn(async { activity::seconds() });
                cx.spawn(async move |_| answer(sample.await.map(Payload::Seconds)))
                    .detach();
                return;
            }
            Operation::PowerMode {} => {
                let mode = cx.update(|app| app.power_mode());
                Ok(Payload::Text(Some(
                    match mode {
                        PowerMode::LowPower => "lowPower",
                        PowerMode::Balanced => "balanced",
                        PowerMode::HighPower => "highPower",
                        PowerMode::Unknown => "unknown",
                    }
                    .into(),
                )))
            }
            #[cfg(not(target_os = "linux"))]
            Operation::PreventIdleSleep { enabled } => self.prevent_idle_sleep(enabled, cx).await,
            #[cfg(target_os = "linux")]
            Operation::PreventIdleSleep { enabled } => {
                let set = self.idle.set(enabled);
                cx.spawn(async move |_| answer(set.await.map(|_| Payload::Done)))
                    .detach();
                return;
            }
            Operation::Focus {}
            | Operation::Minimize {}
            | Operation::ToggleZoom {}
            | Operation::ToggleFullScreen {} => {
                let Some(handle) = window.filter(|_| !self.surface) else {
                    return answer(Err(DesktopError::Unavailable));
                };
                handle
                    .update(cx, |_, window, app| {
                        match op {
                            Operation::Focus {} => {
                                app.activate(true);
                                window.activate_window();
                            }
                            Operation::Minimize {} => window.minimize_window(),
                            Operation::ToggleZoom {} => crate::titlebar::zoom(window),
                            Operation::ToggleFullScreen {} => window.toggle_fullscreen(),
                            _ => return Err(DesktopError::Invalid),
                        }
                        Ok(Payload::Done)
                    })
                    .unwrap_or(Err(DesktopError::Unavailable))
            }
        };
        answer(result);
    }

    // Serialize toggles with the driver stream. sumi resolves the guard
    // immediately on macOS and Windows. Other backends have no implementation.
    #[cfg(not(target_os = "linux"))]
    async fn prevent_idle_sleep(
        &mut self,
        enabled: bool,
        cx: &mut AsyncApp,
    ) -> Result<Payload, DesktopError> {
        if !cfg!(any(target_os = "macos", target_os = "windows")) {
            return Err(DesktopError::Unsupported);
        }
        if !enabled {
            self.idle_guard = None;
        } else if self.idle_guard.is_none() {
            let guard = cx
                .update(|app| app.prevent_idle_sleep("Mirin Metal desktop app"))
                .await
                .map_err(|_| DesktopError::Failed)?;
            self.idle_guard = Some(guard);
        }
        Ok(Payload::Done)
    }
}

#[cfg(test)]
mod prompt_tests;
#[cfg(test)]
mod tests;
