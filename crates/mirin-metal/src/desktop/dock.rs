//! Keep the app icon under a determinate progress bar. Restore the previous
//! Dock view on clear or shutdown, unless another owner has replaced ours.

use objc2::{rc::Retained, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSDockTile, NSImageScaling, NSImageView, NSProgressIndicator,
    NSProgressIndicatorStyle, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::DesktopError;

#[derive(Default)]
pub(super) struct Progress {
    overlay: Option<Overlay>,
}

struct Overlay {
    tile: Retained<NSDockTile>,
    previous: Option<Retained<NSView>>,
    icon: Retained<NSImageView>,
    bar: Option<Retained<NSProgressIndicator>>,
}

pub(super) fn badge(count: Option<u32>) -> Result<(), DesktopError> {
    let main = MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
    let tile = NSApplication::sharedApplication(main).dockTile();
    let label = count.map(|value| NSString::from_str(&value.to_string()));
    tile.setBadgeLabel(label.as_deref());
    Ok(())
}

impl Progress {
    pub(super) fn set(&mut self, value: Option<f64>) -> Result<(), DesktopError> {
        let main = MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
        let Some(value) = value else {
            self.overlay = None;
            return Ok(());
        };
        let overlay = match &mut self.overlay {
            Some(overlay) if overlay.installed() => overlay,
            _ => self.overlay.insert(Overlay::new(main)?),
        };
        overlay.draw(value);
        Ok(())
    }
}

impl Overlay {
    fn new(main: MainThreadMarker) -> Result<Self, DesktopError> {
        let app = NSApplication::sharedApplication(main);
        let tile = app.dockTile();
        let previous = tile.contentView(main);
        let size = tile.size();
        if size.width <= 0.0 || size.height <= 0.0 {
            return Err(DesktopError::Unavailable);
        }
        let image = app
            .applicationIconImage()
            .ok_or(DesktopError::Unavailable)?;
        let icon =
            NSImageView::initWithFrame(NSImageView::alloc(main), NSRect::new(NSPoint::ZERO, size));
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        icon.setImage(Some(&image));
        tile.setContentView(Some(&icon));
        Ok(Self {
            tile,
            previous,
            icon,
            bar: None,
        })
    }

    fn draw(&mut self, value: f64) {
        // NSProgressIndicator coalesces rapid updates until the next run loop.
        // The Dock snapshots the view synchronously and won't redraw on its
        // own. Give each snapshot an indicator initialized to the final value.
        let size = self.icon.bounds().size;
        let frame = NSRect::new(
            NSPoint::new(size.width * 0.1, size.height * 0.08),
            NSSize::new(size.width * 0.8, size.height * 0.14),
        );
        let bar =
            NSProgressIndicator::initWithFrame(NSProgressIndicator::alloc(self.icon.mtm()), frame);
        bar.setStyle(NSProgressIndicatorStyle::Bar);
        bar.setIndeterminate(false);
        bar.setMinValue(0.0);
        bar.setMaxValue(1.0);
        bar.setDoubleValue(value);
        if let Some(previous) = self.bar.take() {
            previous.removeFromSuperview();
        }
        self.icon.addSubview(&bar);
        self.bar = Some(bar);
        self.tile.display();
    }

    fn installed(&self) -> bool {
        let icon: &NSView = &self.icon;
        self.tile
            .contentView(self.icon.mtm())
            .is_some_and(|view| std::ptr::eq(&*view, icon))
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        if self.installed() {
            self.tile.setContentView(self.previous.as_deref());
            self.tile.display();
        }
    }
}
