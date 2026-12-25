//! mirin: pace the window on the main thread without reserving its Metal
//! drawable until Sumi has a scene to present.
use objc2::MainThreadMarker;
use objc2_app_kit::NSWindow;
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};
use sumi::{MouseMoveEvent, PlatformInput};

mod native;
mod presentation;
mod queue;
use native::NativeLink;
use presentation::Presentation;

#[cfg(not(test))]
use Instant as Clock;
#[cfg(test)]
use simulation::Clock;

// mirin: let the app drive on-time redraws between inputs. A quarter
// second without one ends this preference on the next draw.
const INPUT_IDLE: Duration = Duration::from_millis(250);

// mirin: the scheduler needs only the pause switch, so tests can hold one
// without AppKit.
trait PauseSwitch {
    fn is_paused(&self) -> bool;
    fn set_paused(&self, value: bool);
}

pub(crate) struct WindowLink {
    switch: Box<dyn PauseSwitch>,
    // mirin: a fresh source gets its own queue and refresh interval.
    presentation: Option<Presentation>,
}

impl WindowLink {
    pub(crate) fn new(
        window: &NSWindow,
        main: MainThreadMarker,
        callback: impl Fn() + 'static,
    ) -> Self {
        let presentation = window
            .screen()
            .map(|screen| screen.maximumFramesPerSecond())
            .filter(|hz| *hz > 60)
            .map(|hz| Presentation::new(Duration::from_secs(1) / hz as u32));
        Self {
            switch: Box::new(NativeLink::new(window, main, callback)),
            presentation,
        }
    }

    fn set_paused(&self, value: bool) {
        self.switch.set_paused(value);
    }

    fn is_paused(&self) -> bool {
        self.switch.is_paused()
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
    asked: Cell<Option<Instant>>,
    in_callback: Cell<bool>,
    drew: Cell<bool>,
    last_input: Cell<Option<Instant>>,
}

impl WindowFrames {
    pub(crate) fn replace(&self, source: Option<WindowLink>) {
        self.begin_frame();
        self.in_callback.set(false);
        self.last_input.set(None);
        drop(self.source.replace(source));
    }

    /// Note a key, wheel, click or drag. A pointer that only passes over a
    /// busy window leaves its display link alone.
    pub(crate) fn record_input(&self, event: &PlatformInput) {
        if matches!(
            event,
            PlatformInput::KeyDown(_)
                | PlatformInput::Scroll(_)
                | PlatformInput::MouseDown(_)
                | PlatformInput::MouseUp(_)
                | PlatformInput::MouseMove(MouseMoveEvent {
                    pressed_button: Some(_),
                    ..
                })
        ) {
            self.last_input.set(Some(Clock::now()));
        }
    }

    pub(crate) fn is_attached(&self) -> bool {
        self.source.borrow().is_some()
    }

    /// True once when a dirty window can present on the main queue.
    /// A request for an animation tick waits for that tick, unless the
    /// window gave up its last tick to draw the next update on arrival.
    pub(crate) fn wake(&self, allow_local: bool) -> bool {
        let pending = self.demand.get() != Demand::Idle;
        if !pending {
            self.demand.set(if allow_local {
                Demand::Redraw
            } else {
                Demand::Tick
            });
        }
        // App::flush_effects calls this again for each update to a dirty
        // window. A draw's own request expects to wait for the next tick.
        self.asked.set((!self.in_callback.get()).then(Clock::now));
        let source = self.source.borrow();
        let Some(link) = source.as_ref() else {
            return false;
        };
        let paused = link.is_paused();
        let mut local = allow_local;
        if let Some(queue) = &link.presentation {
            // mirin: a posted turn can satisfy the invalidator's second
            // wake. Check for any work left over at the end of the turn.
            let resumes = pending && queue.is_holding();
            if (pending && !resumes) || self.turn_in_progress() {
                return false;
            }
            local |= resumes;
            if !local || !queue.ready(Clock::now(), paused) {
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
        self.local.set(local);
        local
    }

    pub(crate) fn local_frame_pending(&self) -> bool {
        self.local.get()
    }

    fn turn_in_progress(&self) -> bool {
        self.local.get() || self.in_callback.get()
    }

    /// Run one turn, native or local. A backlogged window waits for the
    /// following tick instead, before `take` removes the window's callback,
    /// so that turn sees the newest scene.
    pub(crate) fn turn<T>(&self, take: impl FnOnce() -> Option<T>, draw: impl FnOnce(T)) {
        if self.defer_redraw() {
            return;
        }
        let Some(callback) = take() else {
            return;
        };
        self.begin_frame();
        draw(callback);
        self.end_frame();
    }

    fn begin_frame(&self) {
        self.in_callback.set(true);
        self.local.set(false);
        self.demand.set(Demand::Idle);
        self.drew.set(false);
    }

    // mirin: only coalesce work begun by an invalidation. Leave the
    // source running and the demand intact until the next tick.
    fn defer_redraw(&self) -> bool {
        if self.demand.get() == Demand::Redraw
            && let Ok(mut source) = self.source.try_borrow_mut()
            && let Some(link) = source.as_mut()
            && let Some(queue) = &mut link.presentation
            && queue.defer(Clock::now(), self.asked.get())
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

    pub(crate) fn track_draw(&self) -> Option<impl Fn(Duration) + Send + Sync + use<>> {
        let mut source = self.source.try_borrow_mut().ok()?;
        let queue = source.as_mut()?.presentation.as_mut()?;
        queue.submit(Clock::now())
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
        // mirin: a busy display link can delay input events on macOS.
        // Keep it running for a fast stream between bursts of input. A real
        // tick request always wins, including throttled work and animation.
        if self.demand.get() != Demand::Idle {
            return true;
        }
        self.drew.get()
            && clock.is_none_or(|clock| {
                clock.active(now)
                    && self
                        .last_input
                        .get()
                        .is_none_or(|at| now.duration_since(at) >= INPUT_IDLE)
            })
    }

    fn end_frame(&self) {
        self.in_callback.set(false);
        if let Some(source) = self.source.borrow().as_ref() {
            let pause = !self.needs_tick(source.presentation.as_ref(), Clock::now());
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
mod link_tests;
#[cfg(test)]
mod simulation;
#[cfg(test)]
mod tests;
