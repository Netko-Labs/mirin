//! AppKit uses global points measured up from the primary screen's bottom.
//! The driver uses logical points down from each display's top-left corner.
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel, NSScreen, NSView, NSWindow};
use objc2_foundation::{ns_string, NSNumber, NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::{Action, DesktopError, Frame, Rect};

pub(crate) fn appkit_window(window: &sumi::Window) -> Option<Retained<NSWindow>> {
    window_handle(window).ok()
}

fn window_handle(window: &sumi::Window) -> Result<Retained<NSWindow>, DesktopError> {
    MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
    let handle = HasWindowHandle::window_handle(window).map_err(|_| DesktopError::Unavailable)?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return Err(DesktopError::Unsupported);
    };
    // SAFETY: sumi supplies a live NSView for this borrow. Only touch the
    // view on the main thread and retain its window before leaving the call.
    let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
    view.window().ok_or(DesktopError::Unavailable)
}

fn native(window: &sumi::Window) -> Result<Retained<NSWindow>, DesktopError> {
    let window = window_handle(window)?;
    if window.isMiniaturized() {
        return Err(DesktopError::Unavailable);
    }
    Ok(window)
}

fn screen_id(screen: &NSScreen) -> Option<u64> {
    let number = screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?;
    Some(u64::from(
        number.downcast_ref::<NSNumber>()?.unsignedIntValue(),
    ))
}

fn relative(screen: NSRect, frame: NSRect) -> Rect {
    Rect {
        x: (frame.origin.x - screen.origin.x) as f32,
        y: (screen.origin.y + screen.size.height - frame.origin.y - frame.size.height) as f32,
        width: frame.size.width as f32,
        height: frame.size.height as f32,
    }
}

fn absolute(screen: NSRect, bounds: Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(
            screen.origin.x + f64::from(bounds.x),
            screen.origin.y + screen.size.height - f64::from(bounds.y) - f64::from(bounds.height),
        ),
        NSSize::new(f64::from(bounds.width), f64::from(bounds.height)),
    )
}

pub(super) fn read(window: &sumi::Window, _display_id: u64) -> Result<Frame, DesktopError> {
    let native = native(window)?;
    let screen = native.screen().ok_or(DesktopError::Unavailable)?;
    Ok(Frame {
        display_id: screen_id(&screen).ok_or(DesktopError::Unavailable)?,
        bounds: relative(screen.frame(), native.frame()),
    })
}

pub(super) fn place(window: &sumi::Window, frame: Frame) -> Result<Action, DesktopError> {
    let native = native(window)?;
    let main = MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
    let screen = NSScreen::screens(main)
        .into_iter()
        .find(|screen| screen_id(screen) == Some(frame.display_id))
        .ok_or(DesktopError::Unavailable)?;
    let target = absolute(screen.frame(), frame.bounds);
    Ok(Box::new(move || {
        native.setFrame_display(target, true);
        Ok(())
    }))
}

pub(super) fn always_on_top(window: &sumi::Window, enabled: bool) -> Result<Action, DesktopError> {
    let native = native(window)?;
    Ok(Box::new(move || {
        let level = if enabled {
            NSFloatingWindowLevel
        } else {
            NSNormalWindowLevel
        };
        native.setLevel(level);
        (native.level() == level)
            .then_some(())
            .ok_or(DesktopError::Unavailable)
    }))
}

#[test]
fn convert_both_coordinates_on_a_display_left_of_and_above_primary() {
    let screen = NSRect::new(NSPoint::new(-1200., 720.), NSSize::new(1200., 900.));
    let frame = NSRect::new(NSPoint::new(-1000., 1000.), NSSize::new(601., 500.));
    let rect = relative(screen, frame);
    assert_eq!((rect.x, rect.y), (200., 120.));
    assert_eq!(absolute(screen, rect), frame);
}
