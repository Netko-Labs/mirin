//! The accessibility tree as the adapter has it, kept so the next update
//! costs what changed and carries only the nodes that did.
//!
//! - **The element tree.** Each view's subtree is remembered by the
//!   generation it was made in (`patch::Document::subtree_generation`): a
//!   view whose generation stands is skipped with everything under it, and
//!   only views a patch reached are made again. A whole tree changes every
//!   generation, so it is made again whole.
//! - **Bounds.** They come from the last paint, and move without the tree
//!   changing (a scroll, a resize, a row that grew above). A node is kept
//!   by its place in the frame around it (`place.rs`), which a scroll or a
//!   push from above leaves alone: the layout names the nodes and groups
//!   whose place did change (`layout::Changes`), and only those are placed
//!   again and go in the update when they differ.
//! - **The keyboard.** What is typed in the focused field, its caret and
//!   selection, and the option a focused combo box points at are laid over
//!   that one node, so moving the focus or typing rebuilds nothing.
//! - **A field's text.** Every field's text is runs under its node
//!   (`text.rs`), made from its value as handed over; only the runs that
//!   differ from the field's last ones go in an update.
//!
//! A node is in an update only when it differs from the one last handed
//! over. Nodes that left the tree are never named: AccessKit drops what is
//! no longer under the root.
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

#[cfg(any(target_os = "macos", target_os = "windows"))]
use accesskit::Tree as TreeInfo;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use accesskit::TreeInfo;
use accesskit::{Action, Affine, Node, NodeId, Role, TreeId, TreeUpdate};

use super::follow::Frames;
use super::fragment::Fragment;
use super::place::Placement;
use super::relations::Relations;
use super::text::{self, Laid};
use super::tree::{hidden, node_id, Facts, Targets, ROOT};
use super::walk::Walk;
use crate::layout::LayoutMap;
use crate::patch::Document;

/// A node as last handed over, apart: what its element says, and what the
/// renderer adds.
pub(super) struct Kept {
    /// The node from its element alone: no bounds, a field's value the
    /// driver's.
    pub(super) base: Node,
    /// The view or field it stands for: where its bounds come from, and
    /// where a press or a focus on it goes. None for text, the window, and
    /// a node that is only a frame.
    pub(super) element: Option<Box<str>>,
    /// The frame around it, the group it is the frame of when it is one,
    /// and where that puts it (`place.rs`).
    pub(super) space: Option<u64>,
    pub(super) frame: Option<u64>,
    pub(super) place: Placement,
    /// Whether it is a field, and a secure one: its text is published as
    /// runs, and with the keyboard what is typed stands for the driver's
    /// value (a bullet a character in a secure field).
    pub(super) field: Field,
    /// The update that last made it.
    pub(super) stamp: u64,
}

impl Kept {
    /// The node `id` handed over: its element's, at its bounds, under
    /// `overlay`; a field's with its text runs, which are laid out too.
    fn node(&self, id: NodeId, overlay: Option<&Overlay>) -> (Node, Option<Laid>) {
        let mut node = self.base.clone();
        if let Some(bounds) = self.place.bounds {
            node.set_bounds(bounds);
        }
        if let Some(offset) = self.place.offset {
            node.set_transform(Affine::translate(offset));
        }
        if let Some(overlay) = overlay {
            if let Some(value) = overlay.value.as_deref() {
                node.set_value(value);
            }
            if let Some(active) = overlay.active {
                node.set_active_descendant(active);
            }
        }
        let laid = (self.field != Field::None).then(|| {
            let selection = overlay.and_then(|overlay| overlay.selection);
            let laid = text::lay(id, node.value().unwrap_or_default(), selection);
            node.set_children(laid.ids());
            if let Some(selection) = laid.selection {
                node.set_text_selection(selection);
            }
            laid
        });
        (node, laid)
    }
}

/// Whether a node is a field, and whether its words are secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    /// Not a field: no text runs, nothing typed laid over it.
    None,
    /// A field whose words are published.
    Plain,
    /// A secure field (`secure`, whatever its role): only a bullet a
    /// character is ever published.
    Secure,
}

/// How far a node may be from where its element was painted and still be
/// there: a moved group's nodes are added up in f32 by the layout and in
/// f64 here.
const PLACE_SLACK: f64 = 1e-3;

/// What the node with the keyboard says beyond its element.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Overlay {
    node: NodeId,
    /// What is typed in the field.
    value: Option<String>,
    /// Its selection, from the anchor to the caret (chars).
    selection: Option<(usize, usize)>,
    /// The selected option a combo box points at.
    active: Option<NodeId>,
}

/// The tree's nodes since the last update, and what making them took.
pub(crate) struct Update {
    /// Only the nodes that changed; the whole tree the first time.
    pub tree: TreeUpdate,
    /// How many nodes were made again from their elements.
    pub built: usize,
    /// How many kept nodes were placed again (the layout said they moved).
    pub compared: usize,
}

/// What a window's first update says of its tree.
pub(super) fn tree_info() -> TreeInfo {
    let mut info = TreeInfo::new(ROOT);
    info.toolkit_name = Some("mirin metal".into());
    info
}

/// One window's accessibility tree as last handed to the adapter.
#[derive(Default)]
pub(crate) struct Published {
    kept: HashMap<NodeId, Kept>,
    /// The node that is the frame of each group, the frame around each
    /// frame of the tree, and the nodes placed by where things are in the
    /// window (`place.rs`).
    frames: HashMap<u64, NodeId>,
    around: HashMap<u64, Option<u64>>,
    loose: HashSet<NodeId>,
    /// The window's fragment, over the tree's; none before the first update.
    window: Option<Fragment>,
    overlay: Option<Overlay>,
    /// Each field's text runs as last handed over.
    texts: HashMap<NodeId, Laid>,
    /// Names, and the relations by them (`relations.rs`).
    relations: Relations,
    stamp: u64,
}

impl Published {
    /// Bring the tree in line with `document` as just painted, and say which
    /// nodes changed. `targets` follows: where a press or a focus on each
    /// node goes.
    pub(crate) fn update(
        &mut self,
        document: &Document,
        facts: &Facts,
        targets: &Mutex<Targets>,
    ) -> Update {
        self.stamp += 1;
        let first = self.window.is_none();
        // What moved since the last update; everything may have, the first time.
        let changes = facts.layout.take_changes();
        let frames = Frames {
            frames: &mut self.frames,
            around: &mut self.around,
            loose: &mut self.loose,
        };
        let mut walk = Walk::new(
            document,
            facts,
            &mut self.kept,
            frames,
            &mut self.relations,
            self.stamp,
        );
        let window = walk.window(self.window.take());
        walk.follow(changes.as_ref());
        let Walk {
            mut changed,
            gone,
            built,
            compared,
            ..
        } = walk;
        let selected = window.selected;
        self.window = Some(window);
        // A node whose relations come to something else (a node it names
        // came or went, or says other words) goes in with the node named.
        changed.extend(self.relations.resolve(&self.kept));

        // The element with the keyboard is the focus when it is a node that
        // takes it: a field, or a focusable view.
        let focused = facts.focused.and_then(|element| {
            let id = node_id(element);
            let kept = self.kept.get(&id)?;
            let takes = kept.base.supports_action(Action::Focus);
            (takes && kept.element.as_deref() == Some(element)).then_some((id, kept))
        });
        let overlay = focused.and_then(|(node, kept)| {
            // Secure by the field's own `secure`, never by its role: a
            // secure field may say it is a search.
            let secure = kept.field == Field::Secure;
            let typed = facts.typed.filter(|_| kept.field != Field::None);
            let value = typed.map(|typed| {
                if secure {
                    hidden(typed)
                } else {
                    typed.to_owned()
                }
            });
            let selection = facts.selection.filter(|_| value.is_some());
            let active = selected.filter(|_| kept.base.role() == Role::EditableComboBox);
            (value.is_some() || active.is_some()).then_some(Overlay {
                node,
                value,
                selection,
                active,
            })
        });
        let focus = focused.map_or(ROOT, |(id, _)| id);
        if overlay != self.overlay {
            changed.extend(self.overlay.iter().map(|overlay| overlay.node));
            changed.extend(overlay.iter().map(|overlay| overlay.node));
            self.overlay = overlay;
        }
        changed.sort_unstable_by_key(|id| id.0);
        changed.dedup();

        let mut targets = targets.lock().ok();
        if let Some(targets) = targets.as_mut() {
            for id in &gone {
                targets.forget(*id);
            }
            for id in &changed {
                if let Some(kept) = self.kept.get(id) {
                    targets.set(*id, &kept.base, kept.element.as_deref());
                }
            }
        }
        for id in &gone {
            self.texts.remove(id);
        }
        let mut nodes = Vec::with_capacity(changed.len());
        for id in changed {
            let Some((node, laid)) = self.laid_node(id) else {
                continue;
            };
            nodes.push((id, node));
            if let Some(laid) = laid {
                if let Some(targets) = targets.as_mut() {
                    let starts = laid.starts.iter().copied();
                    targets.set_runs(id, laid.ids().into_iter().zip(starts));
                }
                self.hand_over_runs(id, laid, &mut nodes);
            }
        }
        drop(targets);
        let info = first.then(tree_info);
        Update {
            tree: TreeUpdate {
                nodes,
                tree: info,
                tree_id: TreeId::ROOT,
                focus,
            },
            built,
            compared,
        }
    }

    /// The node `id` as handed over.
    fn node(&self, id: NodeId) -> Option<Node> {
        self.laid_node(id).map(|(node, _)| node)
    }

    /// The node `id` as handed over, and a field's text runs.
    fn laid_node(&self, id: NodeId) -> Option<(Node, Option<Laid>)> {
        let overlay = self.overlay.as_ref().filter(|overlay| overlay.node == id);
        let (mut node, laid) = self.kept.get(&id)?.node(id, overlay);
        self.relations.apply(id, &mut node);
        Some((node, laid))
    }

    /// Field `field`'s runs go in the update where they differ from its
    /// last ones (a run beyond the text's end leaves with the field's
    /// children).
    fn hand_over_runs(&mut self, field: NodeId, laid: Laid, nodes: &mut Vec<(NodeId, Node)>) {
        let before = self.texts.get(&field);
        for (index, run) in laid.runs.iter().enumerate() {
            if before.and_then(|before| before.runs.get(index)) != Some(run) {
                nodes.push(run.clone());
            }
        }
        self.texts.insert(field, laid);
    }

    /// Whether node `id` stands for element `element` (it is not only a frame).
    #[cfg(test)]
    pub(crate) fn stands_for(&self, id: NodeId, element: &str) -> bool {
        let kept = self.kept.get(&id);
        kept.is_some_and(|kept| kept.element.as_deref() == Some(element))
    }

    /// The elements a screen reader can press or focus but has no name
    /// for (`names.rs`).
    pub(crate) fn nameless(&self) -> Vec<String> {
        super::names::nameless(&self.kept, &|id| self.relations.names(id))
    }

    /// Whether nothing is kept (nothing handed over yet, or forgotten).
    pub(crate) fn is_empty(&self) -> bool {
        self.window.is_none()
    }

    /// How many nodes are not where the layout has their elements, as a
    /// screen reader finds them: each node's bounds moved by the frames
    /// above it (AccessKit adds up the transforms on the way to the root).
    pub(crate) fn misplaced(&self, layout: &LayoutMap) -> usize {
        let mut parents = HashMap::new();
        for (id, kept) in &self.kept {
            parents.extend(kept.base.children().iter().map(|child| (*child, *id)));
        }
        let misplaced = |id: &NodeId, kept: &Kept| {
            let Some(element) = kept.element.as_deref() else {
                return kept.place.bounds.is_some();
            };
            let (mut x, mut y, mut at) = (0.0, 0.0, Some(*id));
            while let Some(node) = at.and_then(|id| self.kept.get(&id)) {
                let offset = node.place.offset.unwrap_or_default();
                (x, y) = (x + offset.x, y + offset.y);
                at = at.and_then(|id| parents.get(&id).copied());
            }
            let found = kept
                .place
                .bounds
                .map(|bounds| [bounds.x0 + x, bounds.y0 + y, bounds.x1 + x, bounds.y1 + y]);
            let painted = layout.bounds(element).map(|bounds| {
                let (x, y) = (f64::from(bounds.origin.x), f64::from(bounds.origin.y));
                let (width, height) = (bounds.size.width, bounds.size.height);
                [x, y, x + f64::from(width), y + f64::from(height)]
            });
            match (found, painted) {
                (None, None) => false,
                (Some(found), Some(painted)) => {
                    let far = |(a, b): (&f64, &f64)| (a - b).abs() > PLACE_SLACK;
                    found.iter().zip(&painted).any(far)
                }
                _ => true,
            }
        };
        self.kept
            .iter()
            .filter(|(id, kept)| misplaced(id, kept))
            .count()
    }

    /// How many nodes differ from `other`'s (kept by one and not the other,
    /// or not the same node): none when a tree kept across updates is the
    /// tree made from nothing.
    pub(crate) fn differences(&self, other: &Self) -> usize {
        let differs = |id: &NodeId| self.node(*id) != other.node(*id);
        let here = self.kept.keys().filter(|id| differs(id)).count();
        let there = other.kept.keys();
        here + there.filter(|id| !self.kept.contains_key(id)).count()
    }
}
