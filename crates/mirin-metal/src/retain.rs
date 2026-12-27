//! Retained subtrees: parts of the tree GPUI keeps across frames.
//!
//! Every frame used to build, lay out, prepaint and paint the whole tree, so
//! a frame cost what the tree's size did whatever changed. A view whose
//! subtree renders only from its own content (no renderer-side state such as
//! a field's text, focus, or a scroll offset) becomes a retained subtree
//! (`sumi::retained`, mirin's GPUI fork): it is built only when its content
//! differs from the previous tree (its `version`) or GPUI notified it (a
//! hover style changed), and otherwise keeps its layout and last frame's
//! drawing. Whole trees are compared as they arrive (`Boundaries::sync`).
//! Small sets with unchanged retention rules update only the retained
//! ancestors of each changed node (`Boundaries::sync_patch`).
//!
//! A kept subtree that moved (it scrolled, or what is above it grew) has
//! its drawing copied to where it is now, and one nothing shows of (rows
//! scrolled out of a view) is not drawn at all (`Traits`); GPUI keeps its
//! drawing aside, up to a budget, and copies it back when it shows again.
//! Scroll views paint their content at whole device pixels (`drive.rs`,
//! `scroll_snap`), so a scrolled row lands a whole number of them away,
//! which is what a drawing can be copied by, at any scale factor.

// conventions: >300 lines — the table and its walk; split when next touched

use std::collections::HashMap;

use sumi::{
    div, prelude::*, AnyElement, App, Context, ElementId, Entity, EntityId, SharedString, Window,
};

mod counts;
mod patch;

pub(crate) use counts::take_counts;

use crate::layout::LayoutMap;
use crate::patch::Document;
use crate::render::render_view;
use crate::tree::{Look, NodeSpec, ViewProps};
use crate::window::RootView;

/// The fewest nodes a subtree has to be worth keeping: each kept subtree
/// costs some bookkeeping per frame it is drawn.
const MIN_NODES: usize = 4;

/// What a text grid counts as: one node that draws what many did, so a view
/// with nothing but one is worth keeping (a terminal's row, `text_grid.rs`).
const GRID_NODES: usize = MIN_NODES - 1;

/// What notifications name a retained subtree by (GPUI's hover styles and
/// image loads notify the view they are drawn in): an entity per subtree.
pub(crate) struct Notified;

struct Boundary {
    /// Bumped whenever the subtree's content changes.
    version: u64,
    /// Its group in the layout map (`sim::LayoutMap::touch_group`).
    group: u64,
    /// It was rendered before (as it now is or not).
    rendered: bool,
    entity: Entity<Notified>,
    /// Child indices from the root to it in the current tree.
    path: Vec<u32>,
    /// Found in the latest sync (and only once).
    seen: bool,
    traits: Traits,
}

/// What a subtree holds that decides how its kept drawing may be used.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Traits {
    /// Renders from its content alone: it can be kept at all.
    pure: bool,
    /// No view inside watches its layout (`onLayout` hears of every move,
    /// which a drawing copied elsewhere would not tell it of).
    movable: bool,
    /// No view inside reports hovers (`onHover` must hear the pointer left
    /// though the view scrolled away from under it).
    skippable: bool,
}

impl Traits {
    fn of_view(props: &Look<ViewProps>, children: &[NodeSpec]) -> Traits {
        Traits {
            pure: pure_view(props, children),
            movable: !props.on_layout,
            skippable: !props.on_hover,
        }
    }

    fn and(self, other: Traits) -> Traits {
        Traits {
            pure: self.pure && other.pure,
            movable: self.movable && other.movable,
            skippable: self.skippable && other.skippable,
        }
    }
}

/// The retained subtrees of the current tree, by node id.
#[derive(Default)]
pub(crate) struct Boundaries {
    map: HashMap<String, Boundary>,
    next: u64,
    /// The tree generation the last sync saw (`patch::Document`).
    synced: u64,
    /// What each id'd view's subtree was at the last sync it was walked in
    /// (its traits, nodes): a patch walks only what changed.
    walks: HashMap<String, CachedWalk>,
    /// How many of those were left the last time the ones no longer in the
    /// tree went (`prune_walks`).
    walks_kept: usize,
}

/// The fewest walks kept before any that left the tree are looked for.
const WALKS_PRUNED_PAST: usize = 1024;

/// Keep the view's own contribution separate from the combined subtree value.
/// A change to this view can be masked by an impure or immovable descendant.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CachedWalk {
    own: Traits,
    combined: Traits,
    nodes: usize,
}

/// What a subtree is, as far as keeping it goes.
struct Walk {
    traits: Traits,
    nodes: usize,
    /// Equal to the subtree it was paired with in the previous tree.
    same: bool,
}

impl Boundaries {
    /// Bring the retained subtrees in line with `doc` after an update:
    /// subtrees whose content changed get a new version, new ones are added,
    /// and ones no longer in the tree (or whose id is not unique) are dropped.
    /// After a patch (`by_generation`) a subtree changed when its subtree
    /// generation is newer than the last sync; after a whole tree it is
    /// compared with the one it replaced (`old`; none: all changed).
    pub(crate) fn sync(
        &mut self,
        old: Option<&NodeSpec>,
        doc: &Document,
        by_generation: bool,
        cx: &mut App,
    ) {
        if !enabled() {
            return;
        }
        for boundary in self.map.values_mut() {
            boundary.seen = false;
        }
        let mut path = Vec::new();
        let mut duplicates = Vec::new();
        let synced = self.synced;
        let changed = |id: &str| doc.subtree_generation(id) > synced;
        let changed: Option<&dyn Fn(&str) -> bool> = by_generation.then_some(&changed);
        if !by_generation {
            self.walks.clear();
        }
        self.walk(doc, old, changed, &mut path, &mut duplicates, cx);
        if by_generation {
            self.prune_walks(doc);
        }
        self.synced = doc.generation();
        // After a patch, a subtree that didn't change was not walked: the
        // retained subtrees in it stay.
        self.map.retain(|id, boundary| {
            boundary.seen || (by_generation && doc.subtree_generation(id) <= synced)
        });
        for id in duplicates {
            self.map.remove(&id);
        }
    }

    /// A patch walks only what it changed, so the walks of views it removed
    /// would stay for as long as the window does (each new view's id added
    /// one for good). They go once there are twice as many walks as after
    /// the last time: a patch costs no more for it, amortized.
    fn prune_walks(&mut self, doc: &Document) {
        if self.walks.len() <= 2 * self.walks_kept.max(WALKS_PRUNED_PAST) {
            return;
        }
        self.walks.retain(|id, _| doc.contains(id));
        self.walks_kept = self.walks.len();
    }

    fn walk(
        &mut self,
        node: &NodeSpec,
        old: Option<&NodeSpec>,
        changed: Option<&dyn Fn(&str) -> bool>,
        path: &mut Vec<u32>,
        duplicates: &mut Vec<String>,
        cx: &mut App,
    ) -> Walk {
        let NodeSpec::View { props, children } = node else {
            return Walk {
                traits: Traits {
                    // A field owns its text. An embed's producer can wake the
                    // window with a new picture without changing the tree.
                    pure: !matches!(node, NodeSpec::Input { .. } | NodeSpec::Embed { .. }),
                    movable: true,
                    skippable: true,
                },
                nodes: if matches!(node, NodeSpec::TextGrid { .. }) {
                    GRID_NODES
                } else {
                    1
                },
                same: old == Some(node),
            };
        };
        let old_view = match old {
            Some(NodeSpec::View { props, children }) => Some((props, children)),
            _ => None,
        };
        let by_index = old_view.is_some_and(|(_, old_children)| {
            old_children.len() == children.len()
                && old_children
                    .iter()
                    .zip(children)
                    .all(|(old, new)| crate::render::node_id(old) == crate::render::node_id(new))
        });
        let by_id: HashMap<String, &NodeSpec> = match old_view {
            Some((_, old_children)) if !by_index => old_children
                .iter()
                .filter_map(|child| crate::render::node_id(child).map(|id| (id, child)))
                .collect(),
            _ => HashMap::new(),
        };
        let id = props.id.as_deref();
        if let Some((id, changed)) = id.zip(changed) {
            if !changed(id) {
                if let Some(cached) = self.walks.get(id) {
                    // Unchanged since the last sync: as it was then.
                    return Walk {
                        traits: cached.combined,
                        nodes: cached.nodes,
                        same: true,
                    };
                }
            }
        }
        let own = Traits::of_view(props, children);
        let mut walk = Walk {
            traits: own,
            nodes: 1,
            same: by_index && old_view.is_some_and(|(old_props, _)| old_props == props),
        };
        for (index, child) in children.iter().enumerate() {
            let paired = match old_view {
                Some((_, old_children)) if by_index => old_children.get(index),
                Some(_) => crate::render::node_id(child).and_then(|id| by_id.get(&id).copied()),
                None => None,
            };
            path.push(index as u32);
            let child_walk = self.walk(child, paired, changed, path, duplicates, cx);
            path.pop();
            walk.traits = walk.traits.and(child_walk.traits);
            walk.nodes += child_walk.nodes;
            walk.same &= child_walk.same;
        }
        if let Some(id) = id {
            let cached = CachedWalk {
                own,
                combined: walk.traits,
                nodes: walk.nodes,
            };
            match self.walks.get_mut(id) {
                Some(entry) => *entry = cached,
                None => {
                    self.walks.insert(id.to_owned(), cached);
                }
            }
        }
        if let Some(id) = id.filter(|_| walk.traits.pure && walk.nodes >= MIN_NODES) {
            let same = changed.map_or(walk.same, |changed| !changed(id));
            self.keep(id, same, walk.traits, path, duplicates, cx);
        }
        walk
    }

    fn keep(
        &mut self,
        id: &str,
        same: bool,
        traits: Traits,
        path: &[u32],
        duplicates: &mut Vec<String>,
        cx: &mut App,
    ) {
        if let Some(boundary) = self.map.get_mut(id) {
            if boundary.seen {
                // Two nodes with one id: neither can be found by it.
                duplicates.push(id.to_owned());
                return;
            }
            boundary.seen = true;
            boundary.traits = traits;
            path.clone_into(&mut boundary.path);
            if !same {
                self.next += 1;
                boundary.version = self.next;
            }
            return;
        }
        self.next += 1;
        let boundary = Boundary {
            version: self.next,
            group: self.next,
            rendered: false,
            entity: cx.new(|_| Notified),
            path: path.to_vec(),
            seen: true,
            traits,
        };
        self.map.insert(id.to_owned(), boundary);
    }

    fn get(&self, id: &str) -> Option<&Boundary> {
        self.map.get(id)
    }

    /// The subtree to render for view `id`. One the layout map has dropped
    /// the nodes of, out of the frame too long, is drawn anew, which records
    /// them: a drawing sumi still has does not.
    fn rendered(&mut self, id: &str, layout: &LayoutMap) -> Option<&Boundary> {
        let boundary = self.map.get_mut(id)?;
        if std::mem::replace(&mut boundary.rendered, true) && !layout.keeps(boundary.group) {
            self.next += 1;
            boundary.version = self.next;
        }
        Some(boundary)
    }

    /// The layout group of the retained subtree view `id` is the root of,
    /// when it is one: what the accessibility tree places its nodes in.
    pub(crate) fn group(&self, id: &str) -> Option<u64> {
        self.map.get(id).map(|boundary| boundary.group)
    }
}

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
    // Whether it keeps its length in a scroll view is the one thing its
    // parent decides about how it renders (render.rs); it is part of its version.
    let keeps_length = std::mem::take(&mut view.keeps_length);
    let version = boundary.version * 2 + u64::from(keeps_length);
    let (group, parent) = (boundary.group, view.group);
    let traits = boundary.traits;
    let notified: EntityId = boundary.entity.entity_id();
    let root = cx.entity();
    let node_id: SharedString = id.to_owned().into();
    let layout = view.layout.clone();
    let element = sumi::retained(
        ElementId::Name(node_id.clone()),
        notified,
        version,
        move |window: &mut Window, cx: &mut App| {
            root.update(cx, |view, cx| {
                build(view, &node_id, keeps_length, group, window, cx)
            })
        },
    )
    .movable(traits.movable)
    .skippable(traits.skippable);
    // Of its root alone: what is inside is laid out by taffy, which says
    // whether any of it changed.
    let element = element
        .stretchable(crate::render::draws_nothing_of_its_size(props))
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
mod gpui_tests;
#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod tests;
