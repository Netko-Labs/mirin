//! The focus ring (docs/metal.md, "Focus"): drawn on a focused view after
//! the keyboard moved there (`:focus-visible`), and on a view that says
//! `focusRingShown`, only while the window is active.

use sumi::{div, prelude::*, px, rgba, Div, Stateful, Window};

use crate::tree::ViewProps;
use crate::window::RootView;

/// The ring (design rule KB-2 in Dashi): 2 px wide, 2 px out from the view.
const RING_WIDTH: f32 = 2.0;
const RING_OFFSET: f32 = 2.0;

/// Whether a focusable view draws its ring: it has the keyboard, the keyboard
/// put it there (`:focus-visible`), and its window is the active one. An
/// inactive window shows no ring, as on the Mac; it comes back with the
/// window, where it was, while the keyboard had moved focus last (GPUI draws
/// the window again when it is activated or deactivated).
pub(super) fn ring_shows(visible: bool, focused: bool, active: bool) -> bool {
    visible && focused && active
}

/// A `focusable` view: it can take the keyboard, and draws the ring when it
/// has it after the keyboard moved there.
pub(crate) fn track(
    mut element: Stateful<Div>,
    id: &str,
    props: &ViewProps,
    view: &RootView,
    window: &Window,
) -> Stateful<Div> {
    let Some(handle) = view.focus.handle(id) else {
        return element;
    };
    element = element.track_focus(handle);
    if let Some((color, gap)) = view.focus.ring_on(id, window) {
        element = element.child(ring(color, gap, props.corner_radius));
    }
    element
}

/// Named by a host binary that draws `focusRingShown`: a driver checks for it
/// before it sends the prop (an older host refuses a tree with it).
pub const FOCUS_SHOWN_MARKER: &str = "MIRIN_METAL_FOCUS_SHOWN";

/// The ring a view with `focusRingShown` draws now, in its color; none while
/// the window is inactive, as a focused view's.
pub(crate) fn shown_ring(
    id: &str,
    props: &ViewProps,
    view: &RootView,
    window: &Window,
) -> Option<Div> {
    let (color, gap) = view.focus.order.shown_look(id)?;
    if !window.is_window_active() {
        return None;
    }
    thread_local!(static TRACED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if !TRACED.with(|traced| traced.replace(true)) {
        crate::trace::log(format_args!("{FOCUS_SHOWN_MARKER}: a view showed the ring"));
    }
    Some(ring(color, gap, props.corner_radius))
}

/// The band of a ring's gap (`focusRingGapColor`): this wide, just inside the
/// ring, so what it crosses never meets the ring's color (Dashi's KB-2: 1.5
/// of `onAccent` where the ring crosses the accent).
pub(crate) const GAP_WIDTH: f32 = 1.5;

/// The ring itself: 2 px of `color`, 2 px out, round with the view; with a
/// `gap`, a band of it just inside the ring.
fn ring(color: u32, gap: Option<u32>, corner_radius: f32) -> Div {
    let out = RING_OFFSET + RING_WIDTH;
    let ring = div()
        .absolute()
        .top(px(-out))
        .left(px(-out))
        .right(px(-out))
        .bottom(px(-out))
        .border_2()
        .border_color(rgba(color))
        .rounded(px(corner_radius + out));
    let Some(gap) = gap else {
        return ring;
    };
    // The band sits inside the ring's border box: from the ring's inner edge in.
    ring.child(
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .border(px(GAP_WIDTH))
            .border_color(rgba(gap))
            .rounded(px(corner_radius + RING_OFFSET)),
    )
}
