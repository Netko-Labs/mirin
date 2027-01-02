//! Where an embed is on the desktop, as a browser engine counts: logical
//! pixels from the primary display's top left corner, down. AppKit counts up
//! from that display's bottom.

use objc2_app_kit::{NSScreen, NSWindow};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect};
use sumi::{Pixels, Point, Window};

pub(super) fn on_desktop(window: &Window, origin: Point<Pixels>) -> Option<(f32, f32)> {
    let native = crate::desktop::appkit_window(window)?;
    // The first screen is the primary one, whichever has the keyboard.
    let primary = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    Some(from_top(
        primary.frame().size.height,
        content_on_screen(&native)?,
        (f32::from(origin.x), f32::from(origin.y)),
    ))
}

fn content_on_screen(window: &NSWindow) -> Option<NSRect> {
    Some(window.convertRectToScreen(window.contentView()?.frame()))
}

fn from_top(primary_height: f64, content: NSRect, origin: (f32, f32)) -> (f32, f32) {
    let NSPoint { x, y } = content.origin;
    (
        x as f32 + origin.0,
        (primary_height - y - content.size.height) as f32 + origin.1,
    )
}

#[cfg(test)]
mod tests {
    use super::from_top;
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    fn window(x: f64, y: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(1200.0, 800.0))
    }

    #[test]
    fn counts_down_from_the_primary_display() {
        // 100 points down from the top of a 1117 point display.
        let content = window(40.0, 1117.0 - 100.0 - 800.0);
        assert_eq!(from_top(1117.0, content, (236.0, 8.0)), (276.0, 108.0));
    }

    #[test]
    fn a_display_above_and_to_the_left_is_negative() {
        let content = window(-1500.0, 1200.0);
        assert_eq!(from_top(1117.0, content, (0.0, 0.0)), (-1500.0, -883.0));
    }
}
