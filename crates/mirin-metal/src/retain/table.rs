//! The retained subtrees of the tree, by node id. A whole tree is compared
//! with the one before it as it arrives (`Boundaries::sync`). After a patch
//! nothing is looked at: a subtree's entry is brought in line when a frame
//! renders it (`Boundaries::bring`), by the update its content last changed
//! in. A page that arrives costs what is in sight of it, and an entry can be
//! behind only while nothing renders it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use sumi::{prelude::*, App, Entity};

use super::subtree::{Subtree, Traits};
use super::{enabled, Notified};
use crate::layout::LayoutMap;
use crate::patch::Document;
use crate::tree::{Look, NodeId, NodeSpec, ViewProps};

pub(super) struct Boundary {
    /// Bumped whenever the subtree's content changes.
    pub(super) version: u64,
    /// Its group in the layout map (`sim::LayoutMap::touch_group`).
    pub(super) group: u64,
    /// It was rendered before (as it now is or not).
    rendered: bool,
    pub(super) entity: Entity<Notified>,
    /// Child indices from the root to it in the last whole tree.
    pub(super) path: Rc<[u32]>,
    pub(super) traits: Traits,
    /// The tree generation its content was last looked at in.
    synced: u64,
    /// Found in the latest `sync` (and only once).
    seen: bool,
    /// Whether it was last rendered to keep its length in a scroll view:
    /// the one thing its parent decides about how it renders (render.rs).
    pub(super) keeps_length: bool,
}

impl Boundary {
    /// Its version as sumi is given it.
    pub(super) fn drawn_version(&self) -> u64 {
        self.version * 2 + u64::from(self.keeps_length)
    }
}

#[derive(Default)]
pub(crate) struct Boundaries {
    map: FxHashMap<NodeId, Boundary>,
    /// The last version or group given: no two are the same.
    last: Cell<u64>,
    /// Groups told of before a frame rendered their subtree (`group`).
    told: RefCell<FxHashMap<NodeId, u64>>,
}

/// A path that leads to no node: a patched tree finds its nodes by id.
const NOWHERE: [u32; 1] = [u32::MAX];

/// A subtree, and whether it equals the one it was paired with in the
/// previous tree.
struct Walk {
    subtree: Subtree,
    same: bool,
}

impl Boundaries {
    /// Bring the table in line with a whole tree (or one a failed patch left):
    /// subtrees whose content differs from what `old` had get a new version
    /// (all, without an `old`), new ones are added, and ones no longer in the
    /// tree (or whose id is not unique) are dropped.
    pub(crate) fn sync(&mut self, old: Option<&NodeSpec>, doc: &Document, cx: &mut App) {
        if !enabled() {
            return;
        }
        for boundary in self.map.values_mut() {
            boundary.seen = false;
        }
        let mut duplicates = Vec::new();
        self.walk(doc, old, &mut Vec::new(), &mut duplicates, cx);
        self.map.retain(|_, boundary| boundary.seen);
        for id in duplicates {
            self.map.remove(&id);
        }
        self.told.borrow_mut().clear();
        for boundary in self.map.values_mut() {
            boundary.synced = doc.generation();
        }
    }

    /// Before a whole tree takes `doc`'s place and is compared with it: an
    /// entry no frame brought in line since a patch changed its subtree is of
    /// what was drawn before that patch, whatever the new tree says.
    pub(crate) fn settle(&mut self, doc: &Document) {
        for (id, boundary) in &mut self.map {
            if boundary.synced < doc.subtree_generation(id) {
                boundary.version = next(&self.last);
            }
        }
    }

    /// Let go of what is no longer in a patched tree.
    pub(super) fn forget_left(&mut self, doc: &Document) {
        self.map.retain(|id, _| doc.contains(id));
        self.told.borrow_mut().retain(|id, _| doc.contains(id));
    }

    /// Bring one view's entry in line with a patched tree, before `get`.
    pub(crate) fn bring(
        &mut self,
        props: &Look<ViewProps>,
        children: &[NodeSpec],
        doc: &Document,
        cx: &mut App,
    ) {
        let Some(id) = props.id.as_ref().filter(|_| doc.is_patched() && enabled()) else {
            return;
        };
        let changed = doc.subtree_generation(id);
        let known = self.map.get_mut(id);
        if known.as_ref().is_some_and(|known| known.synced >= changed) {
            return;
        }
        let subtree = Subtree::of_view(props, children, doc);
        match known {
            Some(_) if !subtree.is_worth_keeping() => {
                self.map.remove(id);
            }
            Some(known) => {
                known.version = next(&self.last);
                known.traits = subtree.traits;
                known.synced = changed;
            }
            None if subtree.is_worth_keeping() => {
                self.add(id, subtree.traits, Rc::new(NOWHERE), changed, cx);
            }
            None => {}
        }
    }

    fn walk(
        &mut self,
        node: &NodeSpec,
        old: Option<&NodeSpec>,
        path: &mut Vec<u32>,
        duplicates: &mut Vec<NodeId>,
        cx: &mut App,
    ) -> Walk {
        let NodeSpec::View { props, children } = node else {
            return Walk {
                subtree: Subtree::own(node),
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
        let mut walk = Walk {
            subtree: Subtree::own_view(props, children),
            same: by_index && old_view.is_some_and(|(old_props, _)| old_props == props),
        };
        for (index, child) in children.iter().enumerate() {
            let paired = match old_view {
                Some((_, old_children)) if by_index => old_children.get(index),
                Some(_) => crate::render::node_id(child).and_then(|id| by_id.get(&id).copied()),
                None => None,
            };
            path.push(index as u32);
            let child_walk = self.walk(child, paired, path, duplicates, cx);
            path.pop();
            walk.subtree = walk.subtree.and(child_walk.subtree);
            walk.same &= child_walk.same;
        }
        if let Some(id) = props
            .id
            .as_ref()
            .filter(|_| walk.subtree.is_worth_keeping())
        {
            self.keep(id, &walk, path, duplicates, cx);
        }
        walk
    }

    fn keep(
        &mut self,
        id: &NodeId,
        walk: &Walk,
        path: &[u32],
        duplicates: &mut Vec<NodeId>,
        cx: &mut App,
    ) {
        let Some(boundary) = self.map.get_mut(id) else {
            self.add(id, walk.subtree.traits, path.into(), 0, cx);
            return;
        };
        if boundary.seen {
            // Two nodes with one id: neither can be found by it.
            duplicates.push(id.clone());
            return;
        }
        boundary.seen = true;
        boundary.traits = walk.subtree.traits;
        boundary.path = path.into();
        if !walk.same {
            boundary.version = next(&self.last);
        }
    }

    fn add(&mut self, id: &NodeId, traits: Traits, path: Rc<[u32]>, synced: u64, cx: &mut App) {
        let told = self.told.get_mut().remove(id);
        let boundary = Boundary {
            version: next(&self.last),
            group: told.unwrap_or_else(|| next(&self.last)),
            rendered: false,
            entity: cx.new(|_| Notified),
            path,
            traits,
            synced,
            seen: true,
            keeps_length: false,
        };
        self.map.insert(id.clone(), boundary);
    }

    pub(super) fn get(&self, id: &str) -> Option<&Boundary> {
        self.map.get(id)
    }

    /// The subtree to render for view `id`. One the layout map has dropped
    /// the nodes of, out of the frame too long, is drawn anew, which records
    /// them: a drawing sumi still has does not.
    pub(super) fn rendered(&mut self, id: &str, layout: &LayoutMap) -> Option<&mut Boundary> {
        let boundary = self.map.get_mut(id)?;
        if std::mem::replace(&mut boundary.rendered, true) && !layout.keeps(boundary.group) {
            boundary.version = next(&self.last);
        }
        Some(boundary)
    }

    /// The layout group of the retained subtree view `id` is the root of,
    /// when it is one: what the accessibility tree places its nodes in. It
    /// asks about views no frame rendered yet too, and hears the group they
    /// will have.
    pub(crate) fn group(&self, id: &str, doc: &Document) -> Option<u64> {
        let known = self.map.get(id);
        if !doc.is_patched()
            || known.is_some_and(|known| known.synced >= doc.subtree_generation(id))
        {
            return known.map(|known| known.group);
        }
        if !enabled() {
            return None;
        }
        let NodeSpec::View { props, children } = doc.find(id)? else {
            return None;
        };
        if !Subtree::of_view(props, children, doc).is_worth_keeping() {
            return None;
        }
        Some(known.map_or_else(
            || {
                let mut told = self.told.borrow_mut();
                *told
                    .entry(NodeId::from(id))
                    .or_insert_with(|| next(&self.last))
            },
            |known| known.group,
        ))
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.map.len() + self.told.borrow().len()
    }
}

fn next(last: &Cell<u64>) -> u64 {
    last.set(last.get() + 1);
    last.get()
}

#[cfg(test)]
#[path = "patched_tests.rs"]
mod tests;
