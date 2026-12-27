//! Where each node of the retained tree is (by id), how to reach it, and
//! when it last changed.

use std::cell::Cell;

mod pages;

pub(super) use pages::Index;

use super::error::{error, PatchError};
use super::Touched;
use crate::retain::Subtree;
use crate::tree::{NodeId, NodeSpec};

/// Where a node is (its parent's id; none for the root, or under a node with
/// no id) and when it changed.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub(super) parent: Option<NodeId>,
    // Structural edits can shift siblings. Verify this hint against the ID on every read.
    pub(super) offset: Cell<usize>,
    /// The update its own props, text, or list of children last changed in.
    pub(super) own: u64,
    /// The update anything in its subtree (itself included) last changed in.
    pub(super) subtree: u64,
    /// What `retain.rs` worked out about its subtree, until that changes.
    pub(super) memo: Cell<Option<Subtree>>,
}

/// Every node with an id, where it is. Ids must be unique, and the root must
/// have one, or nothing can be addressed.
pub(super) fn build_index(root: &NodeSpec, generation: u64) -> Result<Index, PatchError> {
    if root.key().is_none() {
        return Err(error("the root has no id"));
    }
    let mut index = Index::default();
    add_subtree(&mut index, root, None, generation, 0)?;
    Ok(index)
}

/// Build and check in one walk, which also says what the subtree concerns. A
/// duplicate stops the commit before the tree changes. The caller discards
/// the partial index on every error.
pub(super) fn add_subtree(
    index: &mut Index,
    node: &NodeSpec,
    parent: Option<&NodeId>,
    generation: u64,
    offset: usize,
) -> Result<Touched, PatchError> {
    let key = match node {
        NodeSpec::View { props, .. } => props.id.clone(),
        NodeSpec::Text { props, .. } => props.id.clone(),
        _ => node.key().map(NodeId::from),
    };
    if let Some(key) = &key {
        let old = index.insert(
            key,
            Entry {
                parent: parent.cloned(),
                offset: Cell::new(offset),
                own: generation,
                subtree: generation,
                memo: Cell::new(None),
            },
        );
        if old.is_some() {
            return Err(error(format!("id {key:?} is already in the tree")));
        }
    }
    let mut touched = Touched::of_node(node);
    if let NodeSpec::View { children, .. } = node {
        for (at, child) in children.iter().enumerate() {
            touched |= add_subtree(index, child, key.as_ref(), generation, at)?;
        }
    }
    Ok(touched)
}

/// Forget a subtree that left, and say what it concerned.
pub(super) fn remove_entries(index: &mut Index, node: &NodeSpec) -> Touched {
    if let Some(key) = node.key() {
        index.remove(key);
    }
    let mut touched = Touched::of_node(node);
    if let NodeSpec::View { children, .. } = node {
        for child in children {
            touched |= remove_entries(index, child);
        }
    }
    touched
}

/// The ids from the root's child down to `id` (empty for the root).
pub(super) fn path<'a>(index: &'a Index, id: &'a str) -> Result<Vec<&'a str>, PatchError> {
    let mut path = Vec::new();
    let mut current = id;
    loop {
        let entry = index
            .get(current)
            .ok_or_else(|| error(format!("no node {current:?}")))?;
        match &entry.parent {
            Some(parent) => {
                path.push(current);
                current = parent;
            }
            None => break,
        }
        if path.len() > index.len() {
            return Err(error("the tree's parents loop"));
        }
    }
    path.reverse();
    Ok(path)
}

/// A stale position costs one scan. Never use a hint to choose the wrong sibling.
pub(super) fn child_offset(children: &[NodeSpec], index: &Index, id: &str) -> Option<usize> {
    let hint = &index.get(id)?.offset;
    let at = hint.get();
    if children.get(at).and_then(NodeSpec::key) == Some(id) {
        return Some(at);
    }
    let at = children.iter().position(|child| child.key() == Some(id))?;
    hint.set(at);
    Some(at)
}

/// Where the node `id` is: the index of each node on the way down from the
/// root, found along its parents.
pub(super) fn slot(root: &NodeSpec, index: &Index, id: &str) -> Result<Vec<usize>, PatchError> {
    let path = path(index, id)?;
    if path.is_empty() && root.key() != Some(id) {
        return Err(error(format!("node {id:?} is not under the root")));
    }
    let mut slot = Vec::with_capacity(path.len());
    let mut node = root;
    for key in &path {
        let NodeSpec::View { children, .. } = node else {
            return Err(error(format!(
                "node {key:?} is under a node that isn't a view"
            )));
        };
        let at = child_offset(children, index, key)
            .ok_or_else(|| error(format!("node {key:?} is not where the index has it")))?;
        slot.push(at);
        node = &children[at];
    }
    Ok(slot)
}

/// The node at `slot`, if the tree still has one there.
pub(super) fn at_slot<'a>(root: &'a mut NodeSpec, slot: &[usize]) -> Option<&'a mut NodeSpec> {
    let mut node = root;
    for &at in slot {
        let NodeSpec::View { children, .. } = node else {
            return None;
        };
        node = children.get_mut(at)?;
    }
    Some(node)
}

/// The node `id`, found from the root along its parents.
fn locate<'a>(
    root: &'a mut NodeSpec,
    index: &Index,
    id: &str,
) -> Result<&'a mut NodeSpec, PatchError> {
    let slot = slot(root, index, id)?;
    at_slot(root, &slot).ok_or_else(|| error(format!("node {id:?} is not where the index has it")))
}

pub(super) fn children_of<'a>(
    root: &'a mut NodeSpec,
    index: &Index,
    id: &str,
) -> Result<&'a mut Vec<NodeSpec>, PatchError> {
    match locate(root, index, id)? {
        NodeSpec::View { children, .. } => Ok(children),
        _ => Err(error(format!("node {id:?} is not a view"))),
    }
}

/// Where in `parent`'s children a node goes: before `before`, else at the end.
pub(super) fn position(
    children: &[NodeSpec],
    index: &Index,
    parent: &str,
    before: Option<&str>,
) -> Result<usize, PatchError> {
    let Some(before) = before else {
        return Ok(children.len());
    };
    let under = index
        .get(before)
        .is_some_and(|entry| entry.parent.as_deref() == Some(parent));
    child_offset(children, index, before)
        .filter(|_| under)
        .ok_or_else(|| error(format!("{before:?} is not a child of {parent:?}")))
}

/// The node's own props or children changed in `generation`.
pub(super) fn touch(index: &mut Index, id: &str, generation: u64) {
    if let Some(entry) = index.get_mut(id) {
        entry.own = generation;
    }
}

/// Mark `id` and its ancestors as having changed below in `generation`,
/// stopping at the first ancestor already marked (its own are too).
pub(super) fn propagate(index: &mut Index, id: NodeId, generation: u64) {
    climb(index, id, |entry| {
        let is_new = entry.subtree != generation;
        entry.subtree = generation;
        is_new
    });
}

/// `propagate`, for nodes whose subtrees are no longer what `retain.rs`
/// remembers. Before any `propagate` of the same generation, so that every
/// ancestor this finds marked has forgotten too.
pub(super) fn propagate_reshaped(index: &mut Index, id: NodeId, generation: u64) {
    climb(index, id, |entry| {
        let is_new = entry.subtree != generation;
        entry.subtree = generation;
        entry.memo.set(None);
        is_new
    });
}

fn climb(index: &mut Index, id: NodeId, mut goes_on: impl FnMut(&mut Entry) -> bool) {
    let mut current = Some(id);
    while let Some(entry) = current.and_then(|id| index.get_mut(&id)) {
        if !goes_on(entry) {
            return;
        }
        current = entry.parent.clone();
    }
}
