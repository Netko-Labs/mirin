//! The retained tree a window shows, changed in place by patches, and when
//! each node last changed.

use std::cell::Cell;
use std::rc::Rc;

use super::apply::{apply_op, Changes};
use super::error::PatchError;
use super::index::{build_index, child_offset, path, propagate, propagate_reshaped, Entry, Index};
use super::undo::Undo;
use super::{PatchOp, Touched};
use crate::retain::Subtree;
use crate::tree::NodeSpec;

/// What a patch changed that the renderer keeps state for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Applied {
    /// What came, went, moved, or changed (`Touched`).
    pub(crate) touched: Touched,
    /// Fields whose props changed (they stayed where they were).
    pub(crate) fields: Vec<String>,
    /// Paths already verified during a small, successful patch consisting only of sets.
    /// Empty means that list synchronization must rediscover rows from the tree.
    pub(crate) set_slots: Vec<Vec<usize>>,
    /// Nodes left the tree (some may have come back).
    pub(crate) left: bool,
}

impl Applied {
    /// A whole tree, or a patch that failed: anything may have changed.
    pub(crate) fn everything() -> Self {
        Self {
            touched: Touched::ALL,
            fields: Vec::new(),
            set_slots: Vec::new(),
            left: true,
        }
    }
}

/// The tree a window shows. A whole tree replaces it; a patch changes it in
/// place (`apply`). Every update has a generation, one more than the last;
/// `own_generation` and `subtree_generation` say which update last changed a
/// node, or anything under it, so the renderer can keep what it built for a
/// subtree whose generation it has seen.
pub(crate) struct Document {
    tree: Rc<NodeSpec>,
    /// Where each node with an id is; built on the first patch after a whole
    /// tree, so a driver that never patches never pays for it.
    index: Option<Index>,
    generation: u64,
    /// The generation of the last whole tree (or failed patch): every node
    /// changed then.
    replaced_at: u64,
}

impl std::ops::Deref for Document {
    type Target = NodeSpec;

    fn deref(&self) -> &NodeSpec {
        &self.tree
    }
}

impl Document {
    pub(crate) fn new(tree: NodeSpec) -> Self {
        Self {
            tree: Rc::new(tree),
            index: None,
            generation: 1,
            replaced_at: 1,
        }
    }

    /// The tree, shared with a frame that walks it. Holding it past the frame
    /// makes the next patch copy the whole tree.
    pub(crate) fn tree(&self) -> &Rc<NodeSpec> {
        &self.tree
    }

    /// Replace the whole tree: every node changes in this generation.
    pub(crate) fn replace(&mut self, tree: NodeSpec) {
        self.generation += 1;
        self.replaced_at = self.generation;
        self.index = None;
        self.tree = Rc::new(tree);
    }

    /// The newest update's generation; it grows by one per update.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The update the node `id`'s own props, text, or list of children last
    /// changed in; an id it doesn't know (none, a node without one) answers
    /// the newest generation, as if it had just changed. For the renderer,
    /// to keep what it built for a node whose own generation it has seen.
    /// (Nothing does now: the accessibility tree, which looked under a view
    /// whose own props changed, hears what left from the layout.)
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn own_generation(&self, id: &str) -> u64 {
        self.lookup(id, |entry| entry.own)
    }

    /// Whether a node has the id `id` (any id, before the first patch after
    /// a whole tree: nothing is indexed until then).
    pub(crate) fn contains(&self, id: &str) -> bool {
        self.index
            .as_ref()
            .is_none_or(|index| index.get(id).is_some())
    }

    /// Whether patches changed this tree since it came whole: only then do
    /// the generations say which of its nodes changed.
    pub(crate) fn is_patched(&self) -> bool {
        self.index.is_some()
    }

    /// Where `retain.rs` keeps what it worked out about the node `id`'s
    /// subtree. A patch that makes it something else empties it.
    pub(crate) fn subtree_memo(&self, id: &str) -> Option<&Cell<Option<Subtree>>> {
        Some(&self.index.as_ref()?.get(id)?.memo)
    }

    /// The update anything in the node `id`'s subtree (itself included) last
    /// changed in; unknown ids answer the newest generation.
    pub(crate) fn subtree_generation(&self, id: &str) -> u64 {
        self.lookup(id, |entry| entry.subtree)
    }

    fn lookup(&self, id: &str, field: fn(&Entry) -> u64) -> u64 {
        match &self.index {
            None => self.replaced_at,
            Some(index) => index.get(id).map_or(self.generation, field),
        }
    }

    /// Apply a patch's ops in order, as one update, and say what renderer
    /// state they may concern. A patch applies whole or not at all: on an
    /// error the ops before it are undone, so the tree is the one before the
    /// patch (never half of it), and every node counts as changed.
    pub(crate) fn apply(&mut self, ops: Vec<PatchOp>) -> Result<Applied, PatchError> {
        self.generation += 1;
        let generation = self.generation;
        let mut index = match self.index.take() {
            Some(index) => index,
            None => match build_index(&self.tree, self.replaced_at) {
                Ok(index) => index,
                Err(error) => {
                    self.replaced_at = generation;
                    return Err(error);
                }
            },
        };
        if Rc::strong_count(&self.tree) > 1 {
            crate::trace::log(format_args!(
                "patch: the tree is still shared; copying it whole"
            ));
        }
        let root = Rc::make_mut(&mut self.tree);
        let mut changes = Changes {
            generation,
            changed: Vec::with_capacity(ops.len().min(256)),
            reshaped: Vec::new(),
            applied: Applied::default(),
            undo: Vec::with_capacity(ops.len().min(256)),
        };
        for op in ops {
            if let Err(error) = apply_op(root, &mut index, op, &mut changes) {
                for step in changes.undo.into_iter().rev() {
                    step.revert(root);
                }
                // The index followed the ops; it is built again when next needed.
                self.replaced_at = generation;
                return Err(error);
            }
        }
        for id in changes.reshaped {
            propagate_reshaped(&mut index, id, generation);
        }
        for id in changes.changed {
            propagate(&mut index, id, generation);
        }
        // No insert, move or remove may have shifted a slot since the op was checked.
        // Don't retain paths for large commits or a possible change in list membership.
        if changes.undo.len() <= 8 && !changes.applied.touched.contains(Touched::LISTS) {
            changes.applied.set_slots = changes
                .undo
                .into_iter()
                .map(|step| match step {
                    Undo::Set { node, .. } => Some(node),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
                .unwrap_or_default();
        }
        self.index = Some(index);
        Ok(changes.applied)
    }

    /// Simulated and accessibility edits can arrive before the first patch
    /// builds the index, including just after a full resynchronization.
    pub(crate) fn find(&self, id: &str) -> Option<&NodeSpec> {
        if self.index.is_some() {
            return self.find_in(&self.tree, id);
        }
        fn walk<'a>(node: &'a NodeSpec, id: &str) -> Option<&'a NodeSpec> {
            if node.key() == Some(id) {
                return Some(node);
            }
            match node {
                NodeSpec::View { children, .. } => children.iter().find_map(|c| walk(c, id)),
                _ => None,
            }
        }
        walk(&self.tree, id)
    }

    /// `find` in `root`, a share of this tree held apart from the document
    /// (a retained subtree built while the view is borrowed, retain.rs).
    pub(crate) fn find_in<'t>(&self, root: &'t NodeSpec, id: &str) -> Option<&'t NodeSpec> {
        let index = self.index.as_ref()?;
        let path = path(index, id).ok()?;
        let mut node: &NodeSpec = root;
        if path.is_empty() {
            return (node.key() == Some(id)).then_some(node);
        }
        for key in &path {
            let NodeSpec::View { children, .. } = node else {
                return None;
            };
            node = &children[child_offset(children, index, key)?];
        }
        Some(node)
    }
}
