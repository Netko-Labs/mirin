//! macOS remote Core Animation trees stay in the producer's GPU process.
//! Only this UI-thread object owns AppKit state. Metal draws over the view.
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
    MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{NSView, NSWindowOrderingMode};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{Bounds, Pixels, Window};

pub(super) struct Layer {
    view: Retained<NSView>,
    context: u32,
    content: Retained<AnyObject>,
}

impl Layer {
    pub(super) fn show(
        slot: &mut Option<Self>,
        window: &Window,
        draw: Bounds<Pixels>,
        radius: f32,
        context: u32,
    ) -> Option<()> {
        let main = MainThreadMarker::new()?;
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        // SAFETY: sumi lends its live NSView for the duration of this paint
        // on the main thread. Its parent retains it throughout the call.
        let metal = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        // SAFETY: The retained superview is accessed only on this UI thread.
        let parent = unsafe { metal.superview()? };
        let clip = draw.intersect(&window.content_mask().bounds);
        let points = |value: Pixels| f64::from(f32::from(value));
        let width = points(clip.size.width).max(0.);
        let height = points(clip.size.height).max(0.);
        let x = points(clip.origin.x);
        let top = points(clip.origin.y);
        let content_rect = NSRect::new(
            NSPoint::new(
                points(draw.origin.x) - x,
                top + height - points(draw.bottom()),
            ),
            NSSize::new(points(draw.size.width), points(draw.size.height)),
        );
        let y = if metal.isFlipped() {
            top
        } else {
            metal.bounds().size.height - top - height
        };
        let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
        let frame = metal.convertRect_toView(rect, Some(&parent));
        // SAFETY: The layer-backed NSView returns a CALayer subclass. Its
        // opaque flag can change when the window's material changes.
        unsafe {
            let drawable: Retained<AnyObject> = msg_send![metal, layer];
            let _: () = msg_send![&*drawable, setOpaque: Bool::NO];
        }
        if slot.as_ref().is_none_or(|layer| layer.context != context) {
            *slot = Some(Self::attach(main, &parent, metal, frame, context)?);
        }
        let layer = slot.as_ref()?;

        if layer.view.frame() != frame {
            layer.view.setFrame(frame);
        }
        // SAFETY: content is the CALayer created in attach. Clip both
        // layers, as a translucent shell may reveal pixels outside the opening.
        unsafe {
            let _: () = msg_send![&*layer.content, setFrame: content_rect];
            let _: () = msg_send![&*layer.content, setCornerRadius: f64::from(radius)];
        }
        Some(())
    }

    fn attach(
        main: MainThreadMarker,
        parent: &NSView,
        metal: &NSView,
        frame: NSRect,
        context: u32,
    ) -> Option<Self> {
        let class = AnyClass::get(c"CALayerHost")?;
        let view = NSView::initWithFrame(NSView::alloc(main), frame);

        // SAFETY: CALayerHost is resolved at runtime. Its contextId is a
        // uint32_t and the parent CALayer retains it until the view leaves.
        let content = unsafe {
            let root: Retained<AnyObject> = msg_send![objc2::class!(CALayer), new];
            let _: () = msg_send![&*view, setLayer: &*root];
            view.setWantsLayer(true);
            let _: () = msg_send![&*root, setMasksToBounds: Bool::YES];
            let flipped: Retained<AnyObject> = msg_send![objc2::class!(CALayer), new];
            let _: () = msg_send![&*flipped, setMasksToBounds: Bool::YES];
            let _: () = msg_send![&*flipped, setGeometryFlipped: Bool::YES];

            let _: () = msg_send![&*root, addSublayer: &*flipped];
            let host: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&*host, setAnchorPoint: NSPoint::new(0., 0.)];
            let _: () = msg_send![&*host, setContextId: context];
            let _: () = msg_send![&*flipped, addSublayer: &*host];
            flipped
        };
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(metal));
        Some(Self {
            view,
            context,
            content,
        })
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
    }
}
