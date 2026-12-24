//! `transitionMs`: a view whose offsets (`top`, `left`, `right`, `bottom`)
//! or `opacity` change in a new tree moves to them over a few hundred ms
//! instead of jumping (a sidebar sliding in from the window's edge). The
//! host eases from where the view is drawn to the new values (ease-out
//! cubic, as `heightTransitionMs`), asks for the display's frames only while
//! it moves, and asks for none once it has arrived: the driver sends one
//! tree, not a frame each.
//!
//! The eased offsets are the view's layout offsets, so everything follows
//! the drawn place, not the target: hit testing (a press lands where the
//! view is drawn), the `onLayout` bounds, and a `material` view's pane,
//! painted from the bounds laid out in that very frame (`glass.rs`). A view
//! moved outside the window is drawn nowhere and sends no pane.
//!
//! The first frame a view is drawn in stands at its values (appearing
//! doesn't animate). A change midway turns from where the view is drawn,
//! over the new tree's `transitionMs`, so a driver can move in slower than
//! it moves out. An offset that comes or goes (set, then absent) jumps.
//! Under Reduce Motion and under a check (`pulse::reduced`) a change jumps
//! to its end. A host that does this says `"motion":true` in its `protocol`
//! line (names `MIRIN_METAL_MOTION`); one from before refuses a tree with
//! `transitionMs`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::height::{ease_out_cubic, MAX_MS};
use crate::tree::{NodeSpec, ViewProps};

/// In the host binary while views may take `transitionMs`.
pub const MOTION_MARKER: &str = "MIRIN_METAL_MOTION";

/// Changes smaller than this (a hundredth of a px, or of full opacity) are no change.
const EPSILON: f32 = 0.01;

/// The transition a view asked for, in ms: positive, finite, at most `MAX_MS`.
pub(crate) fn transition_ms(props: &ViewProps) -> Option<f32> {
    props
        .transition_ms
        .filter(|ms| ms.is_finite() && *ms > 0.0)
        .map(|ms| ms.min(MAX_MS))
}

/// What moves: a view's offsets and its opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub(crate) top: Option<f32>,
    pub(crate) left: Option<f32>,
    pub(crate) right: Option<f32>,
    pub(crate) bottom: Option<f32>,
    pub(crate) opacity: f32,
}

impl Place {
    /// Where the view's props put it.
    pub(crate) fn of(props: &ViewProps) -> Place {
        Place {
            top: props.top,
            left: props.left,
            right: props.right,
            bottom: props.bottom,
            opacity: props.opacity.unwrap_or(1.0).clamp(0.0, 1.0),
        }
    }

    fn near(&self, other: &Place) -> bool {
        let close = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < EPSILON,
            (None, None) => true,
            _ => false,
        };
        close(self.top, other.top)
            && close(self.left, other.left)
            && close(self.right, other.right)
            && close(self.bottom, other.bottom)
            && (self.opacity - other.opacity).abs() < EPSILON
    }

    /// `t` (eased) of the way from `self` to `to`; an offset that comes or
    /// goes is `to`'s.
    fn toward(&self, to: &Place, t: f32) -> Place {
        let mix = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => Some(a + (b - a) * t),
            _ => b,
        };
        Place {
            top: mix(self.top, to.top),
            left: mix(self.left, to.left),
            right: mix(self.right, to.right),
            bottom: mix(self.bottom, to.bottom),
            opacity: self.opacity + (to.opacity - self.opacity) * t,
        }
    }
}

/// One view's place: settled, or on its way.
#[derive(Debug, Clone, Copy, PartialEq)]
struct State {
    from: Place,
    to: Place,
    started: Instant,
    duration: Duration,
    moving: bool,
    /// Frames drawn while moving (traced as it arrives).
    frames: u32,
}

impl State {
    fn settled(at: Place, now: Instant) -> State {
        State {
            from: at,
            to: at,
            started: now,
            duration: Duration::ZERO,
            moving: false,
            frames: 0,
        }
    }

    /// Where it is drawn at `now`, and whether it has arrived.
    fn at(&self, now: Instant) -> (Place, bool) {
        if !self.moving {
            return (self.to, true);
        }
        let total = self.duration.as_secs_f32();
        let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
        let t = if total > 0.0 { elapsed / total } else { 1.0 };
        if t >= 1.0 {
            return (self.to, true);
        }
        (self.from.toward(&self.to, ease_out_cubic(t)), false)
    }
}

/// Every moving view's state, by id.
#[derive(Clone, Default)]
pub(crate) struct Motions(Rc<RefCell<HashMap<String, State>>>);

impl Motions {
    /// Where to draw view `id` at `now`, its props saying `to` over `ms`, and
    /// whether it still moves (the caller asks for the next frame). `jump`
    /// (Reduce Motion, a check) takes a change to its end at once.
    pub(crate) fn place(
        &self,
        id: &str,
        to: Place,
        ms: f32,
        now: Instant,
        jump: bool,
    ) -> (Place, bool) {
        let mut states = self.0.borrow_mut();
        let Some(state) = states.get_mut(id) else {
            states.insert(id.to_owned(), State::settled(to, now));
            return (to, false);
        };
        if !state.to.near(&to) {
            let (drawn, _) = state.at(now);
            *state = if jump {
                State::settled(to, now)
            } else {
                crate::trace::log(format_args!("{MOTION_MARKER}: {id} moves over {ms:.0}ms"));
                State {
                    from: drawn,
                    to,
                    started: now,
                    duration: Duration::from_secs_f32(ms.clamp(0.0, MAX_MS) / 1000.0),
                    moving: true,
                    frames: 0,
                }
            };
        }
        let (drawn, arrived) = state.at(now);
        if state.moving {
            state.frames += 1;
            if arrived {
                crate::trace::log(format_args!(
                    "{MOTION_MARKER}: {id} arrived after {} frames in {:.0}ms",
                    state.frames,
                    now.saturating_duration_since(state.started).as_secs_f64() * 1000.0
                ));
                *state = State::settled(to, now);
            }
        }
        (drawn, !arrived)
    }

    /// Forget views that left the tree or no longer transition.
    pub(crate) fn sync(&self, tree: &NodeSpec) {
        let mut ids = HashSet::new();
        collect_ids(tree, &mut ids);
        self.0.borrow_mut().retain(|id, _| ids.contains(id));
    }

    #[cfg(test)]
    fn moving(&self, id: &str) -> Option<bool> {
        self.0.borrow().get(id).map(|state| state.moving)
    }
}

/// Ids of the views in `node` with a motion transition.
fn collect_ids(node: &NodeSpec, ids: &mut HashSet<String>) {
    if let NodeSpec::View { props, children } = node {
        if let (Some(id), Some(_)) = (props.id.as_ref(), transition_ms(props)) {
            ids.insert(id.to_string());
        }
        for child in children {
            collect_ids(child, ids);
        }
    }
}

#[cfg(test)]
#[path = "motion/tests.rs"]
mod tests;
