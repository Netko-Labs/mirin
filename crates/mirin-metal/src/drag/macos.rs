//! An AppKit dragging source. Offer each file URL as a separate item so
//! Finder and other native targets receive the complete selection.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource,
    NSEvent, NSEventType, NSImage, NSView,
};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize,
    NSString, NSURL,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{FileDragEnded, Window};

struct Completion {
    ended: Cell<Option<FileDragEnded>>,
}

impl Completion {
    fn finish(&self, operation: NSDragOperation) {
        if let Some(ended) = self.ended.take() {
            ended(operation == NSDragOperation::Copy);
        }
    }
}

thread_local! {
    // AppKit has one mouse drag at a time. Keep its source alive until the
    // delegate callback, even if the application replaces the view tree.
    static ACTIVE: Cell<Option<Retained<Source>>> = const { Cell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclass requirements. AppKit creates and
    // calls this delegate exclusively on the main thread.
    #[unsafe(super = NSObject)]
    #[name = "MirinMetalFileDragSource"]
    #[thread_kind = MainThreadOnly]
    #[ivars = Completion]
    struct Source;

    // SAFETY: Source inherits NSObject's implementation of NSObjectProtocol.
    unsafe impl NSObjectProtocol for Source {}

    // SAFETY: Both signatures match NSDraggingSource. The completion is
    // consumed once and cannot unwind through Objective-C.
    unsafe impl NSDraggingSource for Source {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn allowed(
            &self,
            _session: &NSDraggingSession,
            _context: NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _session: &NSDraggingSession, _point: NSPoint, operation: NSDragOperation) {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                let _source = ACTIVE.take();
                self.ivars().finish(operation);
            }));
        }
    }
);

pub(super) fn start(
    window: &Window,
    paths: &[String],
    size: u32,
    ended: FileDragEnded,
) -> Option<()> {
    let mtm = MainThreadMarker::new()?;
    if let Some(active) = ACTIVE.take() {
        ACTIVE.set(Some(active));
        return None;
    }
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return None;
    };
    // SAFETY: sumi lends a live NSView for the lifetime of the window
    // handle. The main-thread marker above guards every use of that view.
    let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
    let native = view.window()?;
    let event = native.currentEvent()?;
    if event.r#type() != NSEventType::LeftMouseDragged
        || event.windowNumber() != native.windowNumber()
        || NSEvent::pressedMouseButtons() & 1 == 0
    {
        return None;
    }
    let point = view.convertPoint_fromView(event.locationInWindow(), None);
    let side = f64::from(size);
    let frame = NSRect::new(
        NSPoint::new(point.x - side / 2.0, point.y - side / 2.0),
        NSSize::new(side, side),
    );
    let image =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(ns_string!("doc"), None)?;
    let items: Vec<_> = paths
        .iter()
        .map(|path| {
            let url = NSURL::fileURLWithPath(&NSString::from_str(path));
            let item = NSDraggingItem::initWithPasteboardWriter(
                NSDraggingItem::alloc(),
                ProtocolObject::from_ref(&*url),
            );
            // SAFETY: NSDraggingItem accepts NSImage as its contents. Both
            // the bounded frame and the image live through session creation.
            unsafe { item.setDraggingFrame_contents(frame, Some(&image)) };
            item
        })
        .collect();
    let source = Source::alloc(mtm).set_ivars(Completion {
        ended: Cell::new(Some(ended)),
    });
    // SAFETY: Initialize the allocated NSObject subclass exactly once.
    let source: Retained<Source> = unsafe { msg_send![super(source), init] };
    ACTIVE.set(Some(source.clone()));
    view.beginDraggingSessionWithItems_event_source(
        &NSArray::from_retained_slice(&items),
        &event,
        ProtocolObject::from_ref(&*source),
    );
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn completion_reports_only_copies_and_runs_once() {
        for (operation, expected) in [
            (NSDragOperation::Copy, true),
            (NSDragOperation::None, false),
            (NSDragOperation::Move, false),
        ] {
            let result = Rc::new(Cell::new(None));
            let seen = result.clone();
            let completion = Completion {
                ended: Cell::new(Some(Box::new(move |value| seen.set(Some(value))))),
            };
            completion.finish(operation);
            completion.finish(NSDragOperation::Copy);
            assert_eq!(result.get(), Some(expected));
        }
    }
}
