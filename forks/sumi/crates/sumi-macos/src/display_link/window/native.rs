//! mirin: the AppKit half of a window's link: the `CADisplayLink`, its
//! target and its place on the main run loop.
use super::PauseSwitch;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, rc::Retained,
    sel,
};
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;

struct Tick {
    callback: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements. This target is
    // created and invoked only on the main run loop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Tick]
    struct SumiWindowTick;

    unsafe impl NSObjectProtocol for SumiWindowTick {}

    impl SumiWindowTick {
        #[unsafe(method(sumiDisplayTick:))]
        fn tick(&self, _link: &CADisplayLink) {
            // The callback can close this window and invalidate the link.
            let tick = self.retain();
            (tick.ivars().callback)();
        }
    }
);

pub(super) struct NativeLink {
    link: Retained<CADisplayLink>,
    _main: MainThreadMarker,
}

impl NativeLink {
    pub(super) fn new(
        window: &NSWindow,
        main: MainThreadMarker,
        callback: impl Fn() + 'static,
    ) -> Self {
        let tick = SumiWindowTick::alloc(main).set_ivars(Tick {
            callback: Box::new(callback),
        });
        // SAFETY: NSObject's designated initializer. The link retains its
        // target, which only holds a weak reference back to the window.
        let target: Retained<SumiWindowTick> = unsafe { msg_send![super(tick), init] };
        // SAFETY: the caller selected this backend on macOS 14+. The method
        // on SumiWindowTick above accepts exactly one CADisplayLink.
        let link =
            unsafe { window.displayLinkWithTarget_selector(&target, sel!(sumiDisplayTick:)) };
        // SAFETY: the marker guarantees we are on the main run loop, which
        // outlives this source. Common modes include drag tracking.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
        Self { link, _main: main }
    }
}

impl PauseSwitch for NativeLink {
    fn is_paused(&self) -> bool {
        self.link.isPaused()
    }

    fn set_paused(&self, value: bool) {
        self.link.setPaused(value);
    }
}

impl Drop for NativeLink {
    fn drop(&mut self) {
        self.link.invalidate();
    }
}
