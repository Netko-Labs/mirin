//! mirin: pace the window on the main thread without reserving its Metal
//! drawable until Sumi has a scene to present.
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, rc::Retained,
    sel,
};
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

mod presentation;
use presentation::Presentation;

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
    // mirin: a fresh source gets its own queue and refresh interval.
    presentation: Option<Presentation>,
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
        let presentation = window
            .screen()
            .map(|screen| screen.maximumFramesPerSecond())
            .filter(|hz| *hz > 60)
            .map(|hz| Presentation::new(Duration::from_secs(1) / hz as u32));
        Self {
            link,
            presentation,
            _main: main,
        }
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

// mirin: the first request sets the kind of work. App::flush_effects
// also asks for a tick for an already dirty window, and an animation
// request can be followed by the invalidator's generic wakeup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Demand {
    #[default]
    Idle,
    Redraw,
    Tick,
}

// mirin: a native tick can beat a posted main-queue turn. Consume the
// request at the start of either callback so a turn cannot run twice.
#[derive(Default)]
pub(crate) struct WindowFrames {
    source: RefCell<Option<WindowLink>>,
    local: Cell<bool>,
    demand: Cell<Demand>,
    in_callback: Cell<bool>,
    drew: Cell<bool>,
}

impl WindowFrames {
    pub(crate) fn replace(&self, source: Option<WindowLink>) {
        self.begin_frame();
        self.in_callback.set(false);
        drop(self.source.replace(source));
    }

    pub(crate) fn is_attached(&self) -> bool {
        self.source.borrow().is_some()
    }

    /// True once when a dirty window can present on the main queue.
    /// A request for an animation tick should always wait for that tick.
    pub(crate) fn wake(&self, allow_local: bool) -> bool {
        let pending = self.demand.get() != Demand::Idle;
        if !pending {
            self.demand.set(if allow_local {
                Demand::Redraw
            } else {
                Demand::Tick
            });
        }
        let source = self.source.borrow();
        let Some(link) = source.as_ref() else {
            return false;
        };
        if link.is_paused() {
            link.set_paused(false);
        } else if !allow_local
            || pending
            || self.in_callback.get()
            || !link
                .presentation
                .as_ref()
                .is_some_and(|queue| queue.ready(Instant::now()))
        {
            return false;
        }
        self.local.set(allow_local);
        allow_local
    }

    pub(crate) fn local_frame_pending(&self) -> bool {
        self.local.get()
    }

    pub(crate) fn begin_frame(&self) {
        self.in_callback.set(true);
        self.local.set(false);
        self.demand.set(Demand::Idle);
        self.drew.set(false);
    }

    // mirin: only coalesce work begun by an invalidation. Leave the
    // source running and the demand intact until the next tick.
    pub(crate) fn defer_redraw(&self) -> bool {
        if self.demand.get() == Demand::Redraw
            && let Ok(mut source) = self.source.try_borrow_mut()
            && let Some(link) = source.as_mut()
            && let Some(queue) = &mut link.presentation
            && queue.defer(Instant::now())
        {
            self.local.set(false);
            return true;
        }
        false
    }

    pub(crate) fn track_draw(&self) -> Option<impl Fn() + Send + Sync + use<>> {
        let mut source = self.source.try_borrow_mut().ok()?;
        let queue = source.as_mut()?.presentation.as_mut()?;
        queue.submit(Instant::now())
    }

    pub(crate) fn presented(&self) {
        // mirin: App::flush_effects can request a tick while the current
        // dirty frame is still being prepared. This draw satisfies that
        // request. Sumi re-arms any animation callbacks after presentation.
        if self.in_callback.get() && self.demand.get() == Demand::Tick {
            self.demand.set(Demand::Idle);
        }
        self.drew.set(true);
    }

    fn idle(&self) -> bool {
        self.demand.get() == Demand::Idle && !self.drew.get()
    }

    pub(crate) fn end_frame(&self) {
        self.in_callback.set(false);
        if self.idle()
            && let Some(source) = self.source.borrow().as_ref()
            // mirin: keep the link live between consecutive fast draws.
            // An empty tick after the burst pauses it.
            && !source.presentation.as_ref().is_some_and(|queue| queue.active(Instant::now()))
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
            "woken": self.demand.get() != Demand::Idle,
            "local_frame_pending": self.local_frame_pending(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_follow_up_wake_keeps_the_original_reason() {
        let frames = WindowFrames::default();
        frames.wake(true);
        frames.wake(false);
        assert_eq!(frames.demand.get(), Demand::Redraw);
        frames.begin_frame();
        frames.wake(false);
        frames.wake(true);
        assert_eq!(frames.demand.get(), Demand::Tick);
        frames.replace(None);
        assert_eq!(frames.demand.get(), Demand::Idle);
    }

    #[test]
    fn a_tick_for_the_current_dirty_frame_does_not_mask_the_next_redraw() {
        let frames = WindowFrames::default();
        frames.begin_frame();
        frames.wake(false);
        frames.presented();
        frames.end_frame();
        frames.wake(true);
        assert_eq!(frames.demand.get(), Demand::Redraw);

        frames.begin_frame();
        frames.presented();
        frames.wake(false);
        frames.end_frame();
        frames.wake(true);
        assert_eq!(frames.demand.get(), Demand::Tick);
    }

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
