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

// mirin: let the app drive on-time redraws between keystrokes. A
// quarter second without a key ends this preference on the next draw.
const TYPING_IDLE: Duration = Duration::from_millis(250);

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
    last_key: Cell<Option<Instant>>,
}

impl WindowFrames {
    pub(crate) fn replace(&self, source: Option<WindowLink>) {
        self.begin_frame();
        self.in_callback.set(false);
        self.last_key.set(None);
        drop(self.source.replace(source));
    }

    pub(crate) fn record_key(&self) {
        self.last_key.set(Some(Instant::now()));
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
        let paused = link.is_paused();
        if let Some(queue) = &link.presentation {
            // mirin: a posted turn can satisfy the invalidator's second
            // wake. Check for any work left over at the end of the turn.
            if pending || self.turn_in_progress() {
                return false;
            }
            if !allow_local || !queue.ready(Instant::now(), paused) {
                if paused {
                    link.set_paused(false);
                }
                return false;
            }
        } else if paused {
            link.set_paused(false);
        } else {
            return false;
        }
        self.local.set(allow_local);
        allow_local
    }

    pub(crate) fn local_frame_pending(&self) -> bool {
        self.local.get()
    }

    fn turn_in_progress(&self) -> bool {
        self.local.get() || self.in_callback.get()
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
            // A local turn can now run with the link paused. A deferred
            // redraw still needs a native tick to retry it.
            if link.is_paused() {
                link.set_paused(false);
            }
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

    fn needs_tick(&self, clock: Option<&Presentation>, now: Instant) -> bool {
        // mirin: a busy display link can delay keyboard events on macOS.
        // Keep it running for a fast stream between typing bursts. A real
        // tick request always wins, including throttled work and animation.
        if self.demand.get() != Demand::Idle {
            return true;
        }
        self.drew.get()
            && clock.is_none_or(|clock| {
                clock.active(now)
                    && self
                        .last_key
                        .get()
                        .is_none_or(|at| now.duration_since(at) >= TYPING_IDLE)
            })
    }

    pub(crate) fn end_frame(&self) {
        self.in_callback.set(false);
        if let Some(source) = self.source.borrow().as_ref() {
            let pause = !self.needs_tick(source.presentation.as_ref(), Instant::now());
            if source.is_paused() != pause {
                source.set_paused(pause);
            }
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
mod tests;
