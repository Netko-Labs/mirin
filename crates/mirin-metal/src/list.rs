//! Virtualized scrolling for long vertical lists. A scrollable column with many
//! children renders as a GPUI `list`: only rows near the viewport are laid out
//! and painted each frame, and measured row heights are cached between frames.
//! Without this, every frame lays out every row, so a list's cost grows with
//! its length rather than with the window.
//!
//! Row heights stay cached across tree updates. Small patches supply the paths
//! to changed rows. Structural updates compare each list's old and new children.
//!
//! The rows are drawn in a group of the layout map (`layout.rs`), the
//! list's content, whose top left is where the list paints it: a scroll
//! moves that group alone, as it does a scroll view's content.

mod patch;
mod rows;

use rows::{find_rows, Spacing};
pub(crate) use rows::{might_wrap_rows, virtualizes, MAX_WRAPPERS};

pub(crate) use patch::sync_patch;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use sumi::{div, list, prelude::*, px, AnyElement, Context, Div, ListAlignment, ListState};

use crate::render::{node_id, record_child_bounds, render_node, watches_layout};
use crate::tree::{Look, NodeSpec, ViewProps};
use crate::window::RootView;

/// How far beyond the viewport rows are laid out, so fast scrolls stay filled.
const OVERDRAW: f32 = 400.0;

/// Renderer-owned state of one virtualized list.
pub(crate) struct VirtualList {
    pub(crate) state: ListState,
    /// The rows, cloned from the tree when it changes (not per frame).
    rows: Rc<Vec<NodeSpec>>,
    spacing: Spacing,
    /// The driver reads or sets this list's offset (`scroll.rs`), so the
    /// rows not laid out yet are counted (`estimate`).
    estimates: bool,
    /// They are, for the rows as they now are.
    counted: Counted,
}

/// How wide a list was when its rows were last counted (`estimate_rows`),
/// and the height each row not laid out was counted at: a list forgets
/// every height when its width changes.
pub(crate) type Counted = Rc<Cell<Option<(f32, f32)>>>;

/// Count the rows of a list not laid out yet at the height of one that is.
/// A list knows a row's height only once it has laid it out, and counts the
/// others as nothing: its content is then as long as the rows it has seen,
/// its offset counts only those above it, and a row far away is reached a
/// screen at a time. That serves a person scrolling; a driver that reads the
/// offset or sends the list to a row needs the whole length. Rows of one
/// height (a file list) are then counted exactly; others by that estimate
/// until they are laid out. False until a row has been laid out to go by;
/// `counted` says whether this call counted them.
///
/// Counted once for a width: a row that changes afterwards keeps the height
/// it had (`invalidate_changed`), and rows that come are counted as they do
/// (`count_new`), so the list's length never falls behind its rows.
pub(crate) fn estimate_rows(state: &ListState, counted: &Cell<Option<(f32, f32)>>) -> bool {
    let width = f32::from(state.viewport_bounds().size.width);
    if counted.get().is_some_and(|(at, _)| at == width) {
        return false;
    }
    // The row under the first one in view has the gap above it, as most do.
    let top = state.logical_scroll_top().item_ix;
    let Some(row) = [top + 1, top]
        .into_iter()
        .find_map(|row| state.bounds_for_item(row))
    else {
        return false;
    };
    // Rows already laid out keep their own height as their estimate.
    let _ = state.clone().with_uniform_item_height(row.size.height);
    counted.set(Some((width, f32::from(row.size.height))));
    true
}

/// Rows came into a list whose rows are counted: they are counted at the
/// height the others were, now, so an offset asked for in the same turn is
/// one in the whole list. (Every row is visited: a list knows no way to
/// give a height to some. Rows come when a folder's listing changes, not
/// when a selection does.)
fn count_new(state: &ListState, counted: &Cell<Option<(f32, f32)>>) {
    if let Some((_, height)) = counted.get() {
        let _ = state.clone().with_uniform_item_height(px(height));
    }
}

impl VirtualList {
    /// Count the rows not laid out yet (`estimate_rows`), from here on.
    /// False while they cannot be: no frame has laid the list out yet.
    pub(crate) fn estimate(&mut self) -> bool {
        self.estimates = true;
        estimate_rows(&self.state, &self.counted);
        self.counted.get().is_some()
    }

    /// The row node `id` is, or is in.
    pub(crate) fn row_of(&self, id: &str) -> Option<usize> {
        fn holds(node: &NodeSpec, id: &str) -> bool {
            if crate::render::node_id(node).as_deref() == Some(id) {
                return true;
            }
            match node {
                NodeSpec::View { children, .. } => children.iter().any(|child| holds(child, id)),
                _ => false,
            }
        }
        self.rows.iter().position(|row| holds(row, id))
    }
}

/// Bring list state in line with a new tree: create state for new lists,
/// invalidate changed rows, and drop lists that left the tree.
pub(crate) fn sync(lists: &mut HashMap<String, VirtualList>, tree: &NodeSpec) {
    let mut found = Vec::new();
    collect(tree, &mut found);
    let mut next = HashMap::with_capacity(found.len());
    for (id, rows, spacing, listened) in found {
        let entry = match lists.remove(id) {
            Some(mut entry) => {
                // A list whose driver reads its offset counts all its rows,
                // as one it has scrolled does, from here on.
                entry.estimates |= listened;
                if entry.spacing == spacing {
                    let keeps = entry.estimates;
                    if let Some(range) = invalidate_changed(&entry.state, &entry.rows, rows, keeps)
                    {
                        if keeps && range.came > range.went {
                            count_new(&entry.state, &entry.counted);
                        }
                        // Only the rows that changed are copied: a selection
                        // changes a few rows of a list of thousands.
                        let from = range.start;
                        Rc::make_mut(&mut entry.rows).splice(
                            from..from + range.went,
                            rows[from..from + range.came].iter().cloned(),
                        );
                    }
                } else {
                    entry.state.reset(rows.len());
                    entry.counted.set(None);
                    entry.rows = Rc::new(rows.to_vec());
                }
                entry.spacing = spacing;
                entry
            }
            None => {
                crate::trace::log(format_args!("virtual list {id}: {} rows", rows.len()));
                VirtualList {
                    state: ListState::new(rows.len(), ListAlignment::Top, px(OVERDRAW)),
                    rows: Rc::new(rows.to_vec()),
                    spacing,
                    estimates: listened,
                    counted: Rc::default(),
                }
            }
        };
        next.insert(id.to_string(), entry);
    }
    *lists = next;
}

/// A list found in the tree: its id, rows and spacing, and whether its
/// driver listens to its offset (`onScroll`).
type Found<'a> = (&'a str, &'a [NodeSpec], Spacing, bool);

fn collect<'a>(node: &'a NodeSpec, out: &mut Vec<Found<'a>>) {
    if let NodeSpec::View { props, children } = node {
        if let (Some(id), Some((rows, spacing, _))) =
            (props.id.as_deref(), find_rows(props, children))
        {
            out.push((id, rows, spacing, props.on_scroll));
            // Rows render through the list; nested lists inside rows are found
            // when walking the rows themselves.
            for row in rows {
                collect(row, out);
            }
            return;
        }
        for child in children {
            collect(child, out);
        }
    }
}

/// The rows a tree changed in a list: from row `start`, `went` of the old
/// rows gave way to `came` new ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Changed {
    start: usize,
    went: usize,
    came: usize,
}

/// Tell the list which rows changed: the range between the unchanged head
/// and tail of the rows, so cached heights survive for every row that did
/// not change. That range, when any did.
///
/// A changed row is laid out again when it next shows. Until then a list
/// counts it as nothing (`ListState::splice`), which is no matter to a list
/// a person scrolls. In one whose driver reads or sets its offset (`keeps`)
/// it would be: a file list changes rows whenever its selection does, and
/// every row above the view that lost its height would move the offset the
/// list tells and the place a `scrollTo` lands (Dashi's Files: Select All at
/// 1200 said 0, and a marquee's step to 98 landed at 722). There a changed
/// row keeps the height it had until it is laid out again
/// (`ListState::remeasure_items`), and only rows that are new have none.
fn invalidate_changed(
    state: &ListState,
    old: &[NodeSpec],
    new: &[NodeSpec],
    keeps: bool,
) -> Option<Changed> {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if prefix == old.len() && old.len() == new.len() {
        return None;
    }
    let room = old.len().min(new.len()) - prefix;
    let mut suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    // The first row has no gap above it; if it changed identity, re-measure
    // the row that becomes first as well.
    if prefix == 0 && suffix > 0 && suffix == new.len().min(old.len()) {
        suffix -= 1;
    }
    let (went, came) = (old.len() - prefix - suffix, new.len() - prefix - suffix);
    if keeps {
        // The rows that stand where others stood keep those heights; the
        // rest of the old ones go, and the rest of the new ones come.
        let stays = went.min(came);
        state.remeasure_items(prefix..prefix + stays);
        if went != came {
            state.splice(prefix + stays..prefix + went, came - stays);
        }
    } else {
        state.splice(prefix..prefix + went, came);
    }
    Some(Changed {
        start: prefix,
        went,
        came,
    })
}

/// Render a virtualized list inside its already-styled container. Padding
/// (the container's and its wrappers') moves inside the list so it scrolls
/// with the rows, as padding inside a CSS scroll container does.
pub(crate) fn render_list(
    mut container: Div,
    props: &Look<ViewProps>,
    view: &mut RootView,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let Some(id) = props.id.as_deref() else {
        return container.into_any_element();
    };
    let Some(entry) = view.lists.get(id) else {
        return container.into_any_element();
    };
    // A list whose driver reads its offset, or has scrolled it, counts all
    // its rows, as soon as one is laid out (`scroll.rs`).
    let counted = entry.estimates.then(|| Rc::clone(&entry.counted));
    let rows = entry.rows.clone();
    let spacing = entry.spacing;
    let layout = view.layout.clone();
    let events = view.events.clone();
    // The rows are a group of the layout map, as a scroll view's content
    // is (`layout/scroll.rs`): its top left is where the list's content is
    // painted (`List::on_content_origin`), so a scroll moves the group and
    // no row.
    let group = crate::layout::scroll_group(id);
    let around = view.group;
    let rows_group = Some(group);
    let render_row = cx.processor(move |view: &mut RootView, index: usize, window, cx| {
        let Some(node) = rows.get(index) else {
            return div().into_any_element();
        };
        let outer = std::mem::replace(&mut view.group, rows_group);
        let element = render_node(node, view, window, cx);
        view.group = outer;
        // GPUI's list applies only vertical padding; horizontal padding goes
        // on each row.
        let mut row = div()
            .w_full()
            .flex()
            .flex_col()
            .pl(px(spacing.left))
            .pr(px(spacing.right))
            .child(element);
        if index > 0 && spacing.gap > 0.0 {
            row = row.pt(px(spacing.gap));
        }
        if let Some(id) = node_id(node) {
            let watch = watches_layout(node);
            let (layout, events) = (layout.clone(), events.clone());
            row = row.on_children_prepainted(move |bounds, _window, _cx| {
                if let Some(bounds) = bounds.first() {
                    record_child_bounds(&layout, &events, &id, watch, *bounds, rows_group);
                }
            });
        }
        row.into_any_element()
    });
    container.style().padding = Default::default();
    let state = entry.state.clone();
    let layout = view.layout.clone();
    let rows_element = list(state.clone(), render_row)
        .on_content_origin(move |origin, _window, _cx| {
            layout.touch_group(group, around, origin, true);
        })
        .size_full()
        .pt(px(spacing.top))
        .pb(px(spacing.bottom));
    let activity = view
        .scroll_activity
        .entry(id.to_string())
        .or_default()
        .clone();
    let reporter = crate::scroll::Reporter::of(id, props, view);
    // After the list, so the list has laid out its viewport when the bar reads it.
    let bar = crate::scrollbar::bars_for(
        crate::scrollbar::Scrolled::List(state.clone()),
        activity,
        reporter,
    );
    let Some(counted) = counted else {
        return container.child(rows_element).child(bar).into_any_element();
    };
    // After the list too: a row is laid out to go by.
    let count = sumi::canvas(
        move |_, window, _cx| {
            if estimate_rows(&state, &counted) {
                // The rows are laid out again at their estimates, and the bar with them.
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0();
    container
        .child(rows_element)
        .child(count)
        .child(bar)
        .into_any_element()
}

#[cfg(test)]
mod tests;
