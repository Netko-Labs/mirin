//! Native caption actions in an app's unified toolbar. sumi maps these hit
//! areas to Win32's non-client buttons, including the maximize flyout.
use accesskit::{Action, Role};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{div, prelude::*, px, rgb, rgba, Window, WindowControlArea};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture},
        WindowsAndMessaging::{
            GetMessagePos, PostMessageW, ShowWindowAsync, HTCAPTION, SC_CLOSE, SC_MAXIMIZE,
            SC_MINIMIZE, SC_MOVE, SC_RESTORE, SW_MAXIMIZE, SW_RESTORE, WM_SYSCOMMAND,
        },
    },
};

use super::{Chrome, Controls, TitleBar};
use crate::tree::{parse_color, NodeSpec};

// Same leading and trailing insets as the other movable controls. Leave
// the top resize edge clear even when the area is at the window origin.
const LEFT: f32 = 14.;
const BUTTON: f32 = 25.;
const HEIGHT: f32 = 48.;

pub(crate) struct Caption {
    pub(crate) visible: bool,
    pub(crate) origin: Option<(f32, f32)>,
}

impl Caption {
    pub(crate) fn chrome(&self) -> Chrome {
        let (x, y) = self.origin.unwrap_or_default();
        Chrome::effective(
            TitleBar::Unified,
            Some(Controls {
                x,
                y,
                width: LEFT + 3. * BUTTON + 10.,
                height: HEIGHT,
            }),
            true,
        )
    }

    pub(crate) fn draw(&self, window: &Window, tree: &NodeSpec) -> impl IntoElement + use<> {
        let (x, y) = self.origin.unwrap_or_default();
        // The app can choose a surface of the opposite tone to Windows.
        let dark = match tree {
            NodeSpec::View { props, .. } => props.background.as_deref().and_then(parse_color),
            _ => None,
        }
        .map(|color| {
            let c = rgba(color);
            c.r * 0.299 + c.g * 0.587 + c.b * 0.114 < 0.5
        })
        .unwrap_or_else(|| crate::events::is_dark(window.appearance()));
        let ink = if dark { 0xf3f4f6 } else { 0x323942 };
        let hover = if dark { 0xffffff24 } else { 0x00000014 };
        let button = |area, glyph: &'static str, label: &'static str, command| {
            div()
                .id(label)
                .window_control_area(area)
                .occlude()
                .role(Role::Button)
                .aria_label(label)
                .on_a11y_action(Action::Click, move |_, window, _| {
                    system_command(window, command)
                })
                .flex()
                .items_center()
                .justify_center()
                .size(px(BUTTON))
                .rounded_full()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.))
                .line_height(px(10.))
                .text_color(rgb(ink))
                .hover(move |style| {
                    if command == SC_CLOSE {
                        style.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff))
                    } else {
                        style.bg(rgba(hover))
                    }
                })
                .child(glyph)
        };
        let (icon, label, action) = if window.is_maximized() {
            ("\u{e923}", "Restore", SC_RESTORE)
        } else {
            ("\u{e922}", "Maximize", SC_MAXIMIZE)
        };
        div()
            .absolute()
            .left(px(x + LEFT))
            .top(px(y + (HEIGHT - BUTTON) / 2.))
            .flex()
            .flex_row()
            .child(button(
                WindowControlArea::Min,
                "\u{e921}",
                "Minimize",
                SC_MINIMIZE,
            ))
            .child(button(WindowControlArea::Max, icon, label, action))
            .child(button(
                WindowControlArea::Close,
                "\u{e8bb}",
                "Close",
                SC_CLOSE,
            ))
    }
}

// A drag region's descendants get first refusal on the press. Only then
// start the system move loop, after the input callback returns to Win32.
pub(crate) fn start_move(window: &Window) {
    if !window.is_fullscreen() {
        system_command(window, SC_MOVE | HTCAPTION);
    }
}

pub(crate) fn zoom(window: &Window) {
    if !window.is_fullscreen() {
        system_command(
            window,
            if window.is_maximized() {
                SC_RESTORE
            } else {
                SC_MAXIMIZE
            },
        );
    }
}

fn system_command(window: &Window, command: u32) {
    let Ok(raw) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = raw.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    // SAFETY: This window owns the live HWND on the UI thread. Release
    // only its own mouse capture. The queued message contains no pointers.
    unsafe {
        // A double click arrives with mouse capture. Like the native caption
        // buttons, request the new show state without entering a modal loop.
        if matches!(command, SC_MAXIMIZE | SC_RESTORE) {
            let show = if command == SC_RESTORE {
                SW_RESTORE
            } else {
                SW_MAXIMIZE
            };
            let _ = ShowWindowAsync(hwnd, show);
            return;
        }
        let mut position = LPARAM::default();
        if command == (SC_MOVE | HTCAPTION) {
            if GetCapture() != hwnd || ReleaseCapture().is_err() {
                return;
            }
            position = LPARAM(GetMessagePos() as isize);
        }
        if let Err(error) = PostMessageW(
            Some(hwnd),
            WM_SYSCOMMAND,
            WPARAM(command as usize),
            position,
        ) {
            eprintln!("[mirin-metal] window command failed: {error}");
        }
    }
}
