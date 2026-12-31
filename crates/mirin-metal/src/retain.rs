//! Retained subtrees: parts of the tree GPUI keeps across frames.
//!
//! Every frame used to build, lay out, prepaint and paint the whole tree, so
//! a frame cost what the tree's size did whatever changed. A view whose
//! subtree renders only from its own content (no renderer-side state such as
//! a field's text, focus, or a scroll offset) becomes a retained subtree
//! (`sumi::retained`, mirin's GPUI fork): it is built only when its content
//! differs from the previous tree (its `version`) or GPUI notified it (a
//! hover style changed), and otherwise keeps its layout and last frame's
//! drawing. Whole trees are compared as they arrive (`Boundaries::sync`);
//! a patched tree says which subtrees changed, and each is asked about as a
//! frame renders it (`Boundaries::bring`).
//!
//! A kept subtree that moved (it scrolled, or what is above it grew) has
//! its drawing copied to where it is now, and one nothing shows of (rows
//! scrolled out of a view) is not drawn at all (`Traits`); GPUI keeps its
//! drawing aside, up to a budget, and copies it back when it shows again.
//! Scroll views paint their content at whole device pixels (`drive.rs`,
//! `scroll_snap`), so a scrolled row lands a whole number of them away,
//! which is what a drawing can be copied by, at any scale factor.
//!
//! A small subtree with a field in it is kept too, but live
//! (`sumi::Retained::live`): every whole frame builds it, and a letter typed
//! draws it alone over the last frame (`over.rs`).

use sumi::{div, prelude::*, AnyElement, App, Context, ElementId, EntityId, SharedString, Window};

mod bumped;
mod counts;
pub(crate) mod over;
mod subtree;
mod table;

pub(crate) use counts::take_counts;
pub(crate) use subtree::Subtree;
pub(crate) use table::Boundaries;

use crate::render::render_view;
use crate::tree::{Look, NodeSpec, ViewProps};
use crate::window::RootView;

/// What notifications name a retained subtree by (GPUI's hover styles and
/// image loads notify the view they are drawn in): an entity per subtree.
pub(crate) struct Notified;

/// Whether subtrees are kept (`MIRIN_METAL_RETAIN=0` draws every frame
/// whole, as before: for comparing the two).
fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("MIRIN_METAL_RETAIN").map_or(true, |value| value != "0"))
}

/// Whether a view renders from its own props alone (its children are
/// checked separately): nothing it draws reads renderer-side state that
/// changes without its content changing or GPUI notifying it.
pub(crate) fn pure_view(props: &Look<ViewProps>, children: &[NodeSpec]) -> bool {
    !(props.focusable
        || props.focus_group
        || props.focus_trap
        || props.focus_ring_shown
        || props.selects_on_focus
        || props.focus_ring_color.is_some()
        || props.focus_ring_gap_color.is_some()
        || props.on_window_key
        || props.on_key_down
        || props.scroll
        || props.scroll_x
        || props.height_transition_ms.is_some()
        // Its place follows the clock (`motion.rs`).
        || props.transition_ms.is_some()
        // Its opacity follows the clock (`pulse.rs`).
        || props.pulse.is_some()
        // Its pane is painted with each frame (`glass.rs`).
        || props.material.is_some()
        || props.drag_files.is_some()
        || props.on_drop
        || crate::list::virtualizes(props, children))
}

/// The node at `path` from `root`.
fn node_at<'a>(root: &'a NodeSpec, path: &[u32]) -> Option<&'a NodeSpec> {
    path.iter().try_fold(root, |node, &index| match node {
        NodeSpec::View { children, .. } => children.get(index as usize),
        _ => None,
    })
}

/// A retained subtree for the view `props`, when it is one.
pub(crate) fn boundary(
    props: &Look<ViewProps>,
    view: &mut RootView,
    cx: &mut Context<RootView>,
) -> Option<AnyElement> {
    let id = props.id.as_deref()?;
    let boundary = view.boundaries.rendered(id, &view.layout)?;
    let keeps_length = std::mem::take(&mut view.keeps_length);
    boundary.keeps_length = keeps_length;
    let version = boundary.drawn_version();
    let (group, parent) = (boundary.group, view.group);
    let traits = boundary.traits;
    let notified: EntityId = boundary.entity.entity_id();
    let live = traits.live;
    let root = cx.entity();
    let node_id: SharedString = id.to_owned().into();
    let layout = view.layout.clone();
    let element = sumi::retained(
        ElementId::Name(node_id.clone()),
        notified,
        version,
        move |window: &mut Window, cx: &mut App| {
            root.update(cx, |view, cx| {
                let around = std::mem::replace(&mut view.live, live.then_some(notified));
                let element = build(view, &node_id, keeps_length, group, window, cx);
                view.live = around;
                element
            })
        },
    )
    .movable(traits.movable)
    .skippable(traits.skippable)
    .patchable(true)
    .live(live);
    // Of its root alone: what is inside is laid out by taffy, which says
    // whether any of it changed.
    let element = element
        .stretchable(!live && crate::render::draws_nothing_of_its_size(props))
        .on_prepaint(move |draw, bounds, _window, _cx| {
            layout.touch_group(group, parent, bounds.origin, draw.drew());
            counts::count(draw);
        });
    Some(element.into_any_element())
}

/// Build a retained subtree's elements (GPUI asks when it changed).
fn build(
    view: &mut RootView,
    id: &str,
    keeps_length: bool,
    group: u64,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    // Shared only while it is built: a tree held past the frame makes the
    // next patch copy it whole.
    let tree = std::rc::Rc::clone(view.tree.tree());
    // Found by id after a patch (paths of unchanged subtrees may be stale);
    // after a whole tree by the path its sync recorded.
    let node = view.tree.find_in(&tree, id).or_else(|| {
        view.boundaries
            .get(id)
            .and_then(|boundary| node_at(&tree, &boundary.path))
    });
    let Some(NodeSpec::View { props, children }) = node else {
        return div().into_any_element();
    };
    let parent = view.group.replace(group);
    view.keeps_length = keeps_length;
    let element = render_view(props, children, view, window, cx);
    view.group = parent;
    element
}

#[cfg(test)]
mod apart_tests;
#[cfg(test)]
mod churn_tests;
#[cfg(test)]
mod gpui_tests;
#[cfg(test)]
mod over_case_tests;
#[cfg(test)]
mod over_field_tests;
#[cfg(test)]
mod over_mixed_tests;
#[cfg(test)]
mod over_spot_tests;
#[cfg(test)]
mod over_tests;
#[cfg(test)]
mod over_wide_tests;
#[cfg(test)]
mod over_windows_tests;
#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod tests;
