//! Place a regular window in display-local logical coordinates. Always
//! resolve the target again, since a saved monitor may have disappeared.

use serde::{Deserialize, Serialize};
use sumi::{App, AsyncApp, Window, WindowHandle};

use super::{display::Rect, wire::MAX_ID, DesktopError, Operation, Payload};
use crate::window::RootView;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "macos")]
pub(crate) use macos::appkit_window;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as platform;

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod platform {
    use super::*;
    pub(super) fn read(_: &Window, _: u64) -> Result<Frame, DesktopError> {
        Err(DesktopError::Unsupported)
    }
    pub(super) fn place(_: &Window, _: Frame) -> Result<Action, DesktopError> {
        Err(DesktopError::Unsupported)
    }
    pub(super) fn always_on_top(_: &Window, _: bool) -> Result<Action, DesktopError> {
        Err(DesktopError::Unsupported)
    }
}

// Resizing can synchronously re-enter the event loop on macOS and Windows.
// Run the final OS call immediately after releasing sumi's app/window borrow.
type Action = Box<dyn FnOnce() -> Result<(), DesktopError>>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Frame {
    display_id: u64,
    #[serde(flatten)]
    bounds: Rect,
}

impl Frame {
    pub(super) fn valid(&self) -> bool {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.bounds;
        self.display_id <= MAX_ID
            && x.abs() <= 1_000_000.
            && y.abs() <= 1_000_000.
            && (1.0..=16384.).contains(&width)
            && (1.0..=16384.).contains(&height)
    }

    fn fit(self, id: u64, screen: Rect, work: Rect) -> Result<Self, DesktopError> {
        // Some platforms report global origins and others already report
        // display-local ones. Only the offset between these two matters.
        let left = work.x - screen.x;
        let top = work.y - screen.y;
        let width = self.bounds.width.min(work.width);
        let height = self.bounds.height.min(work.height);
        let bounds = Rect {
            x: left + (self.bounds.x - left).clamp(0., work.width - width),
            y: top + (self.bounds.y - top).clamp(0., work.height - height),
            width,
            height,
        };
        let frame = Self {
            display_id: id,
            bounds,
        };
        frame
            .valid()
            .then_some(frame)
            .ok_or(DesktopError::Unavailable)
    }

    fn target(self, window: &Window, app: &App) -> Result<Self, DesktopError> {
        let display = app
            .find_display(self.display_id.into())
            .or_else(|| window.display(app))
            .or_else(|| app.primary_display())
            .ok_or(DesktopError::Unavailable)?;
        self.fit(
            display.id().into(),
            Rect::read(display.bounds())?,
            Rect::read(display.visible_bounds())?,
        )
    }
}

pub(super) async fn run(
    op: Operation,
    handle: Option<WindowHandle<RootView>>,
    cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    let handle = handle.ok_or(DesktopError::Unavailable)?;
    // An X11 manager temporarily unmaps the client while decorating it.
    // This can outlast the first rendered frame. Retry only an unavailable
    // request (no X mutation sent), yielding to the UI thread between tries.
    #[cfg(target_os = "linux")]
    for delay in [8, 16, 32, 64] {
        match apply(op.clone(), handle, cx) {
            Err(DesktopError::Unavailable) => {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(delay))
                    .await
            }
            result => return result,
        }
    }
    apply(op, handle, cx)
}

fn apply(
    op: Operation,
    handle: WindowHandle<RootView>,
    cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    if let Operation::WindowBounds {} = op {
        return handle
            .update(cx, |_, window, app| {
                let id = window.display(app).ok_or(DesktopError::Unavailable)?.id();
                let frame = platform::read(window, id.into())?;
                frame
                    .valid()
                    .then_some(Payload::Frame(frame))
                    .ok_or(DesktopError::Unavailable)
            })
            .map_err(|_| DesktopError::Unavailable)?;
    }
    let action = handle
        .update(cx, |_, window, app| {
            if window.is_fullscreen() {
                return Err(DesktopError::Unavailable);
            }
            match op {
                Operation::SetWindowBounds { bounds } => {
                    // AppKit also reports an ordinary work-area-sized frame as maximized.
                    if !cfg!(target_os = "macos") && window.is_maximized() {
                        return Err(DesktopError::Unavailable);
                    }
                    platform::place(window, bounds.target(window, app)?)
                }
                Operation::SetAlwaysOnTop { enabled } => platform::always_on_top(window, enabled),
                _ => Err(DesktopError::Invalid),
            }
        })
        .map_err(|_| DesktopError::Unavailable)??;
    action()?;
    Ok(Payload::Done)
}

#[cfg(test)]
mod tests;
