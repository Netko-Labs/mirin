//! The window's title bar style (`NativeHostOptions.titleBar`,
//! `MIRIN_METAL_TITLEBAR`). `unified` asks a compositor that supports it
//! (Dashi's `dashi-chrome-v1`) to drop its title bar and draw only the window
//! controls over the app's own toolbar; the compositor then reports the area
//! the controls cover. On macOS the host measures AppKit's standard buttons
//! in the unified title bar and can position them through sumi.
//! On Windows the host provides the movable buttons.
//! Compositors without unified chrome keep the standard title bar.

#[cfg(target_os = "windows")]
pub(crate) mod windows;

pub(crate) fn zoom(window: &sumi::Window) {
    #[cfg(target_os = "windows")]
    windows::zoom(window);
    #[cfg(not(target_os = "windows"))]
    window.zoom_window();
}

impl crate::window::RootView {
    pub(crate) fn show_controls(&mut self, window: &mut sumi::Window, visible: bool) {
        #[cfg(target_os = "windows")]
        if let Some(caption) = &mut self.caption {
            caption.visible = visible;
            window.refresh();
            return;
        }
        window.set_window_controls_visible(visible);
    }

    pub(crate) fn place_controls(&mut self, window: &mut sumi::Window, origin: Option<(f32, f32)>) {
        #[cfg(target_os = "windows")]
        if let Some(caption) = &mut self.caption {
            if caption.origin != origin {
                caption.origin = origin;
                self.events.chrome(caption.chrome());
                window.refresh();
            }
            return;
        }
        set_origin(self, window, origin);
    }
}

/// The title bar style an app asks for, or the one a window effectively has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TitleBar {
    /// The compositor's own title bar above the app's content.
    #[default]
    Standard,
    /// The app's content runs to the top edge; the compositor's window
    /// controls are drawn over it.
    Unified,
}

impl TitleBar {
    /// Wire name, as in `NativeHostOptions.titleBar` and the `chrome` event.
    pub fn name(self) -> &'static str {
        match self {
            TitleBar::Standard => "standard",
            TitleBar::Unified => "unified",
        }
    }

    /// Parse a `MIRIN_METAL_TITLEBAR` value: exactly `standard` or `unified`.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "standard" => Ok(TitleBar::Standard),
            "unified" => Ok(TitleBar::Unified),
            other => Err(format!(
                "unknown title bar {other:?}; use \"standard\" or \"unified\""
            )),
        }
    }
}

/// The area the compositor's window controls cover, in window pixels: the
/// app keeps it empty.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Controls {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// What a window reports about its chrome: the style it effectively has
/// (`unified` only where the compositor honored it), the controls' area, and
/// whether the app can place them (`windowControlsOrigin`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chrome {
    pub title_bar: TitleBar,
    pub controls: Option<Controls>,
    pub movable: bool,
}

impl Chrome {
    /// The chrome for a window that asked for `requested`, given the area the
    /// compositor reported (none without the protocol or when it declined)
    /// and whether it places them where the app asks (`movable`).
    pub fn effective(requested: TitleBar, controls: Option<Controls>, movable: bool) -> Self {
        match (requested, controls) {
            (TitleBar::Unified, Some(controls)) => Chrome {
                title_bar: TitleBar::Unified,
                controls: Some(controls),
                movable,
            },
            _ => Chrome {
                title_bar: TitleBar::Standard,
                controls: None,
                movable: false,
            },
        }
    }
}

/// Measure the entire row of native buttons in top-left logical points.
/// AppKit supplies their sizes and spacing, which can vary with the OS.
#[cfg(target_os = "macos")]
pub(crate) fn appkit_controls(window: &sumi::Window) -> Option<Controls> {
    use objc2_app_kit::NSWindowButton;

    let native = crate::desktop::appkit_window(window)?;
    let content = native.contentView()?;
    let button_bounds = |kind| {
        let button = native.standardWindowButton(kind)?;
        Some(button.convertRect_toView(button.bounds(), Some(&content)))
    };
    let close = button_bounds(NSWindowButton::CloseButton)?;
    let zoom = button_bounds(NSWindowButton::ZoomButton)?;
    let left = close.origin.x.min(zoom.origin.x);
    let right = (close.origin.x + close.size.width).max(zoom.origin.x + zoom.size.width);
    let top = if content.isFlipped() {
        close.origin.y
    } else {
        content.bounds().size.height - close.origin.y - close.size.height
    };
    Some(Controls {
        x: left as f32,
        y: top as f32,
        width: (right - left) as f32,
        height: close.size.height as f32,
    })
}

/// Apply both live requests and the last origin saved across a window hide.
pub(crate) fn set_origin(
    _view: &crate::window::RootView,
    window: &sumi::Window,
    origin: Option<(f32, f32)>,
) {
    use sumi::{point, px};
    #[cfg(target_os = "macos")]
    if let Some(home) = _view.native_controls {
        let (x, y) = origin.unwrap_or((home.x, home.y));
        let size = window.viewport_size();
        let x = x.clamp(0.0, (f32::from(size.width) - home.width).max(0.0));
        let y = y.clamp(0.0, (f32::from(size.height) - home.height).max(0.0) / 2.0);
        window.set_traffic_light_position(point(px(x), px(y)));
        _view.events.chrome(Chrome::effective(
            TitleBar::Unified,
            Some(Controls { x, y, ..home }),
            true,
        ));
        return;
    }
    window.set_window_controls_origin(origin.map(|(x, y)| point(px(x), px(y))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_the_two_styles() {
        assert_eq!(TitleBar::parse("standard"), Ok(TitleBar::Standard));
        assert_eq!(TitleBar::parse("unified"), Ok(TitleBar::Unified));
        for bad in ["", "Unified", " unified", "unified ", "none", "hidden"] {
            assert!(TitleBar::parse(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn names_round_trip() {
        for style in [TitleBar::Standard, TitleBar::Unified] {
            assert_eq!(TitleBar::parse(style.name()), Ok(style));
        }
    }

    #[test]
    fn unified_needs_the_compositor_to_report_controls() {
        let controls = Controls {
            x: 0.0,
            y: 0.0,
            width: 80.0,
            height: 28.0,
        };
        assert_eq!(
            Chrome::effective(TitleBar::Unified, Some(controls), false),
            Chrome {
                title_bar: TitleBar::Unified,
                controls: Some(controls),
                movable: false,
            }
        );
        // No Dashi protocol (or not honored): the standard title bar.
        let fallback = Chrome {
            title_bar: TitleBar::Standard,
            controls: None,
            movable: false,
        };
        assert_eq!(Chrome::effective(TitleBar::Unified, None, true), fallback);
        // Controls the app never asked for are not reported.
        assert_eq!(
            Chrome::effective(TitleBar::Standard, Some(controls), true),
            fallback
        );
    }

    #[test]
    fn controls_are_movable_only_where_they_are() {
        let controls = Controls {
            x: 556.0,
            y: 8.0,
            width: 76.0,
            height: 38.0,
        };
        let chrome = Chrome::effective(TitleBar::Unified, Some(controls), true);
        assert!(chrome.movable);
        assert!(!Chrome::effective(TitleBar::Unified, None, true).movable);
    }
}
