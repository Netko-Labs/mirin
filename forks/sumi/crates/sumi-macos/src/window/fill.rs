//! mirin: remember the windowed frame across a title-bar Fill gesture.
use objc2_foundation::NSRect;

#[derive(Default)]
pub(super) struct Fill {
    saved: Option<(NSRect, NSRect)>,
}

impl Fill {
    /// Return the frame to restore, or save the current one before AppKit
    /// fills the screen. A resize or display change starts a new pair.
    pub(super) fn toggle(
        &mut self,
        frame: NSRect,
        screen: Option<NSRect>,
        zoomed: bool,
    ) -> Option<NSRect> {
        let saved = self.saved.take();
        let screen = screen?;
        if zoomed || frame == screen {
            return saved
                .filter(|(_, original)| *original == screen)
                .map(|(prior, _)| prior);
        }
        self.saved = Some((frame, screen));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSPoint, NSSize};

    #[test]
    fn restore_uses_the_latest_windowed_frame_on_the_same_screen() {
        let mut fill = Fill::default();
        let frame = |x, width| NSRect::new(NSPoint::new(x, 0.), NSSize::new(width, 800.));
        let screen = frame(0., 1600.);
        let small = frame(100., 800.);
        let resized = frame(120., 900.);
        assert_eq!(fill.toggle(small, Some(screen), false), None);
        assert_eq!(fill.toggle(screen, Some(screen), true), Some(small));
        assert_eq!(fill.toggle(small, Some(screen), false), None);
        assert_eq!(fill.toggle(resized, Some(screen), false), None);
        assert_eq!(fill.toggle(screen, Some(screen), false), Some(resized));
        assert_eq!(fill.toggle(small, Some(screen), false), None);
        let other = frame(1600., 1600.);
        assert_eq!(fill.toggle(other, Some(other), true), None);
    }
}
