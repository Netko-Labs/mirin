//! Desktop services run on the same foreground executor as the window.
//! Requests stay in the driver's stream, including during startup and hides.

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
mod signals;
pub(crate) use signals::observe;
#[cfg(target_os = "linux")]
mod screenshot;
#[cfg(target_os = "macos")]
#[path = "desktop/screenshot/macos.rs"]
mod screenshot;
mod shell;
mod shortcuts;
mod tray;
#[cfg(target_os = "windows")]
mod win32;
mod wire;

#[cfg(target_os = "windows")]
pub(crate) use win32::taskbar::watch_taskbar;

use std::sync::mpsc::Sender;
use sumi::{AsyncApp, ClipboardItem, PowerMode, WindowHandle};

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
    tray: tray::Tray,
    #[cfg(target_os = "macos")]
    menu: menu::ApplicationMenu,
    shortcuts: shortcuts::Shortcuts,
    #[cfg(target_os = "linux")]
    launcher: launcher::Launcher,
    #[cfg(target_os = "macos")]
    dock: dock::Progress,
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
        let result = match op {
            #[cfg(target_os = "linux")]
            Operation::SetProgress { value } => {
                let progress = self.launcher.set(value);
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
            Operation::SetTray { tray } => {
                let set = self.tray.set(tray, events);
                cx.spawn(async move |_| {
                    answer(set.await.map(|_| Payload::Done));
                })
                .detach();
                return;
            }
            #[cfg(target_os = "macos")]
            Operation::SetApplicationMenu { menus } => self
                .menu
                .set(request.id, menus, events)
                .map(|_| Payload::Done),
            #[cfg(not(target_os = "macos"))]
            Operation::SetApplicationMenu { .. } => Err(DesktopError::Unsupported),
            Operation::SetGlobalShortcuts { shortcuts } => {
                self.shortcuts.set(shortcuts, events, cx, answer);
                return;
            }
            Operation::OpenDialog { .. } | Operation::SaveDialog { .. }
                if self.surface || window.is_none() =>
            {
                Err(DesktopError::Unavailable)
            }
            Operation::OpenDialog { .. }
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
                    let result = match op {
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        Operation::CaptureScreenshot {} => {
                            screenshot::capture(window, cx).await.map(Payload::Text)
                        }
                        Operation::OpenDialog {
                            directory,
                            multiple,
                        } => open(directory, multiple, window, cx).await,
                        Operation::SaveDialog { directory, name } => {
                            save(directory, name, window, cx).await
                        }
                        _ => Err(DesktopError::Invalid),
                    };
                    busy.set(false);
                    answer(result);
                })
                .detach();
                return;
            }
            Operation::Notify { title, body } => {
                cx.spawn(async move |cx| {
                    answer(
                        notify::send(request.id, title, body, cx)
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
            Operation::ReadText {} => cx.update(|app| {
                let text = app.read_from_clipboard().and_then(|item| item.text());
                if text.as_ref().is_some_and(|value| value.contains('\0')) {
                    return Err(DesktopError::Failed);
                }
                Ok(Payload::Text(text))
            }),
            Operation::WriteText { text } => {
                cx.update(|app| app.write_to_clipboard(ClipboardItem::new_string(text)));
                Ok(Payload::Done)
            }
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
                            Operation::ToggleZoom {} => window.zoom_window(),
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

async fn open(
    directory: bool,
    multiple: bool,
    _window: Option<WindowHandle<RootView>>,
    _cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    #[cfg(target_os = "linux")]
    let paths = linux::open(directory, multiple, linux::parent(_window, _cx)?).await?;
    #[cfg(not(target_os = "linux"))]
    let paths = dialog::open(directory, multiple, _cx).await?;
    if let Some(items) = &paths {
        if items.is_empty()
            || (!multiple && items.len() != 1)
            || items.iter().any(|s| !wire::valid_path(s))
        {
            return Err(DesktopError::Failed);
        }
    }
    Ok(Payload::Paths(paths))
}

async fn save(
    directory: String,
    name: String,
    _window: Option<WindowHandle<RootView>>,
    _cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    #[cfg(target_os = "linux")]
    let path = linux::save(directory, name, linux::parent(_window, _cx)?).await?;
    #[cfg(not(target_os = "linux"))]
    let path = dialog::save(directory, name, _cx).await?;
    if path.as_deref().is_some_and(|s| !wire::valid_path(s)) {
        return Err(DesktopError::Failed);
    }
    Ok(Payload::Text(path))
}

#[cfg(test)]
mod tests;
