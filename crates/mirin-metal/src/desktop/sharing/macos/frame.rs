//! One system snapshot of the selected window. Encode in memory. No screen
//! content is written to a file, logged, or retained between requests.
use std::{ptr::NonNull, time::Duration};

use base64::{engine::general_purpose::STANDARD, Engine};
use block2::RcBlock;
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
    AnyThread,
};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSDictionary, NSRect};

use super::{picker::Window, wait, AsyncApp, Completion, DesktopError};

const MAX_EDGE: usize = 1280;
const MAX_PNG: usize = 8 * 1024 * 1024;

struct Image(CFRetained<CGImage>);

// SAFETY: A CGImage is an immutable snapshot, retained inside the arbitrary
// completion queue and handed off once for conversion on the main thread.
unsafe impl Send for Image {}

fn dimensions(width: f64, height: f64) -> Result<(usize, usize), DesktopError> {
    if !width.is_finite() || !height.is_finite() || width < 1. || height < 1. {
        return Err(DesktopError::Unavailable);
    }
    let scale = (MAX_EDGE as f64 / width.max(height)).min(1.);
    Ok((
        (width * scale).round().max(1.) as usize,
        (height * scale).round().max(1.) as usize,
    ))
}

fn png(image: Image) -> Result<String, DesktopError> {
    let width = CGImage::width(Some(&image.0));
    let height = CGImage::height(Some(&image.0));
    if !(1..=MAX_EDGE).contains(&width) || !(1..=MAX_EDGE).contains(&height) {
        return Err(DesktopError::Failed);
    }
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image.0);
    // SAFETY: An empty dictionary contains no invalid keys or values.
    let data = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .ok_or(DesktopError::Failed)?;
    if data.is_empty() || data.len() > MAX_PNG {
        return Err(DesktopError::Failed);
    }
    Ok(STANDARD.encode(data.to_vec()))
}

pub(super) async fn capture(window: &Window, cx: &mut AsyncApp) -> Result<String, DesktopError> {
    let manager = AnyClass::get(c"SCScreenshotManager").ok_or(DesktopError::Unsupported)?;
    let config = AnyClass::get(c"SCStreamConfiguration").ok_or(DesktopError::Unsupported)?;
    let filter = window.filter();
    // SAFETY: The selected SCContentFilter exposes its contentRect as
    // CGRect in screen points from macOS 14 onwards.
    let bounds: NSRect = unsafe { msg_send![filter, contentRect] };
    let (width, height) = dimensions(bounds.size.width, bounds.size.height)?;
    let (tx, rx) = Completion::pair();
    let completion = RcBlock::new(move |image: *mut CGImage, error: *mut AnyObject| {
        let result = NonNull::new(image)
            .filter(|_| error.is_null())
            .map(|image| {
                // SAFETY: SCScreenshotManager guarantees a non-null callback
                // image is valid for the block invocation. Retain it before exit.
                Image(unsafe { CFRetained::retain(image) })
            })
            .ok_or(DesktopError::Failed);
        tx.finish(result);
    });
    // SAFETY: These selectors and their parameter types are declared by
    // SCStreamConfiguration and SCScreenshotManager on macOS 14+. The system
    // retains the arguments and copies the block for asynchronous delivery.
    unsafe {
        let settings: Retained<AnyObject> = msg_send![config, new];
        let _: () = msg_send![&*settings, setWidth: width];
        let _: () = msg_send![&*settings, setHeight: height];
        let _: () = msg_send![&*settings, setShowsCursor: false];
        let _: () = msg_send![&*settings, setCapturesAudio: false];
        let _: () = msg_send![&*settings, setIgnoreShadowsSingleWindow: true];
        let _: () = msg_send![manager, captureImageWithFilter: filter,
            configuration: &*settings, completionHandler: &*completion];
    }
    png(wait(rx, Duration::from_secs(15), cx).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_bounds_preserve_aspect_without_upscaling() {
        assert_eq!(dimensions(320., 200.), Ok((320, 200)));
        assert_eq!(dimensions(3840., 2160.), Ok((1280, 720)));
        assert_eq!(dimensions(800., 1600.), Ok((640, 1280)));
        assert!(dimensions(f64::INFINITY, 1.).is_err());
        assert!(dimensions(12., 0.).is_err());
        assert!(dimensions(12., f64::NAN).is_err());
    }
}
