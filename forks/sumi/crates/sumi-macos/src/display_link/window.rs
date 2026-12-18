//! mirin: pace the window on the main thread without reserving its Metal
//! drawable until Sumi has a scene to present.
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, rc::Retained,
    sel,
};
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;
use std::cell::{Cell, RefCell};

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

pub(crate) struct WindowLink {
    link: Retained<CADisplayLink>,
    _main: MainThreadMarker,
}

impl WindowLink {
    pub(crate) fn new(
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

    pub(crate) fn set_paused(&self, value: bool) {
        self.link.setPaused(value);
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.link.isPaused()
    }
}

impl Drop for WindowLink {
    fn drop(&mut self) {
        self.link.invalidate();
    }
}

// mirin: a native tick can beat a posted main-queue turn. Consume the
// request at the start of either callback. Only new requests during the
// callback should keep the link running if it has nothing to present.
#[derive(Default)]
pub(crate) struct WindowFrames {
    source: RefCell<Option<WindowLink>>,
    local: Cell<bool>,
    woken: Cell<bool>,
    drew: Cell<bool>,
}

impl WindowFrames {
    pub(crate) fn replace(&self, source: Option<WindowLink>) {
        self.begin_frame();
        drop(self.source.replace(source));
    }

    pub(crate) fn is_attached(&self) -> bool {
        self.source.borrow().is_some()
    }

    /// True exactly once when invalidation resumes an idle display link.
    /// A request for an animation tick should always wait for that tick.
    pub(crate) fn wake(&self, allow_local: bool) -> bool {
        self.woken.set(true);
        let source = self.source.borrow();
        if let Some(link) = source.as_ref()
            && link.is_paused()
        {
            link.set_paused(false);
            self.local.set(allow_local);
            return allow_local;
        }
        false
    }

    pub(crate) fn local_frame_pending(&self) -> bool {
        self.local.get()
    }

    pub(crate) fn begin_frame(&self) {
        self.local.set(false);
        self.woken.set(false);
        self.drew.set(false);
    }

    pub(crate) fn presented(&self) {
        self.drew.set(true);
    }

    fn idle(&self) -> bool {
        !self.woken.get() && !self.drew.get()
    }

    pub(crate) fn end_frame(&self) {
        if self.idle()
            && let Some(source) = self.source.borrow().as_ref()
        {
            source.set_paused(true);
        }
    }

    pub(crate) fn debug_state(&self) -> serde_json::Value {
        let source = self.source.borrow();
        serde_json::json!({
            "kind": "CADisplayLink",
            "attached": source.is_some(),
            "paused": source.as_ref().map(WindowLink::is_paused),
            "woken": self.woken.get(),
            "local_frame_pending": self.local_frame_pending(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_and_reentrant_requests_keep_the_source_running() {
        let frames = WindowFrames::default();
        frames.begin_frame();
        assert!(frames.idle());
        frames.presented();
        assert!(!frames.idle());
        frames.begin_frame();
        frames.wake(false);
        assert!(!frames.idle());
        frames.begin_frame();
        assert!(frames.idle());
    }

    #[test]
    fn native_tick_or_detach_cancels_an_outstanding_local_turn() {
        let frames = WindowFrames::default();
        frames.local.set(true);
        frames.begin_frame();
        frames.wake(false);
        assert!(!frames.local_frame_pending());
        frames.local.set(true);
        frames.replace(None);
        assert!(!frames.local_frame_pending());
        assert!(!frames.wake(true), "a hidden window never draws locally");
    }
}
