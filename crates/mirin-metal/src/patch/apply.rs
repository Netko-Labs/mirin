//! One patch op applied to the tree and its index, with what it changed and
//! how to take it back.

use super::document::Applied;
use super::error::{error, PatchError};
use super::index::{
    add_subtree, at_slot, child_offset, children_of, path, position, remove_entries, slot, touch,
    Index,
};
use super::undo::Undo;
use super::{PatchOp, Touched};
use crate::retain::Subtree;
use crate::tree::{NodeId, NodeSpec};

/// What one patch's ops changed so far.
pub(super) struct Changes {
    pub(super) generation: u64,
    /// Nodes whose own props changed, for `propagate`.
    pub(super) changed: Vec<NodeId>,
    /// Nodes whose children changed, or whose props make them another kind
    /// of subtree (`retain::Subtree`), for `propagate_reshaped`.
    pub(super) reshaped: Vec<NodeId>,
    pub(super) applied: Applied,
    /// How to take back each op applied, should a later one fail.
    pub(super) undo: Vec<Undo>,
}

/// How far up from a node whose children change a scroll view may make a
/// list of them (`list.rs` looks through up to four wrappers).
const LIST_DEPTH: usize = crate::list::MAX_WRAPPERS + 1;

/// Whether `id` or one of its nearest ancestors scrolls: its children may
/// make (or stop making) a virtualized list.
fn near_scroll(root: &NodeSpec, index: &Index, id: &str) -> Result<bool, PatchError> {
    let path = path(index, id)?;
    let mut node = root;
    let mut nearest = scrolls(node).then_some(0);
    for (depth, key) in path.iter().enumerate() {
        let NodeSpec::View { children, .. } = node else {
            break;
        };
        let Some(at) = child_offset(children, index, key) else {
            break;
        };
        node = &children[at];
        if scrolls(node) {
            nearest = Some(depth + 1);
        }
    }
    Ok(nearest.is_some_and(|depth| path.len() - depth <= LIST_DEPTH))
}

fn scrolls(node: &NodeSpec) -> bool {
    matches!(node, NodeSpec::View { props, .. } if props.scroll)
}

pub(super) fn apply_op(
    root: &mut NodeSpec,
    index: &mut Index,
    op: PatchOp,
    changes: &mut Changes,
) -> Result<(), PatchError> {
    let generation = changes.generation;
    match op {
        PatchOp::Insert {
            parent,
            before,
            node,
        } => {
            if near_scroll(root, index, &parent)? {
                changes.applied.touched |= Touched::LISTS;
            }
            changes.applied.touched |= Touched::of_subtree(&node);
            let parent_slot = slot(root, index, &parent)?;
            let children = children_of(root, index, &parent)?;
            let at = position(children, index, &parent, before.as_deref())?;
            add_subtree(index, &node, Some(&parent), generation, at)?;
            children.insert(at, *node);
            changes.undo.push(Undo::Take {
                parent: parent_slot,
                at,
            });
            touch(index, &parent, generation);
            changes.reshaped.push(parent);
        }
        PatchOp::Remove { id } => {
            let parent = index
                .get(&id)
                .ok_or_else(|| error(format!("no node {id:?}")))?
                .parent
                .clone()
                .ok_or_else(|| error(format!("{id:?} has no parent to leave")))?;
            if near_scroll(root, index, &parent)? {
                changes.applied.touched |= Touched::LISTS;
            }
            let parent_slot = slot(root, index, &parent)?;
            let children = children_of(root, index, &parent)?;
            let at = position(children, index, &parent, Some(&id))?;
            let removed = children.remove(at);
            changes.applied.left = true;
            changes.applied.touched |= Touched::of_subtree(&removed);
            remove_entries(index, &removed);
            changes.undo.push(Undo::Put {
                parent: parent_slot,
                at,
                node: removed,
            });
            touch(index, &parent, generation);
            changes.reshaped.push(parent);
        }
        PatchOp::Move { id, parent, before } => {
            let from = index
                .get(&id)
                .ok_or_else(|| error(format!("no node {id:?}")))?
                .parent
                .clone()
                .ok_or_else(|| error(format!("{id:?} has no parent to leave")))?;
            if before.as_deref() == Some(id.as_str())
                || path(index, &parent)?.contains(&id.as_str())
            {
                return Err(error(format!("{id:?} can't go inside or before itself")));
            }
            // Checked before anything changes: `before` is under the new parent.
            if let Some(before) = before.as_deref() {
                let under = index
                    .get(before)
                    .is_some_and(|entry| entry.parent.as_deref() == Some(parent.as_str()));
                if !under {
                    return Err(error(format!("{before:?} is not a child of {parent:?}")));
                }
            }
            if near_scroll(root, index, &from)? || near_scroll(root, index, &parent)? {
                changes.applied.touched |= Touched::LISTS;
            }
            // Checked before anything changes: the new parent is a view.
            children_of(root, index, &parent)?;
            let from_slot = slot(root, index, &from)?;
            let children = children_of(root, index, &from)?;
            let at = position(children, index, &from, Some(&id))?;
            let node = children.remove(at);
            changes.applied.touched |= Touched::of_subtree(&node);
            let into = slot(root, index, &parent)?;
            let children = children_of(root, index, &parent)?;
            let to = position(children, index, &parent, before.as_deref())?;
            children.insert(to, node);
            changes.undo.push(Undo::Move {
                from: from_slot,
                at,
                into,
                to,
            });
            if let Some(entry) = index.get_mut(&id) {
                entry.parent = Some(parent.clone());
                entry.offset.set(to);
            }
            touch(index, &from, generation);
            touch(index, &parent, generation);
            changes.reshaped.push(from);
            changes.reshaped.push(parent);
        }
        PatchOp::Set { id, node } => {
            if node.key() != Some(id.as_str()) {
                return Err(error(format!("set {id:?}: the node must keep its id")));
            }
            if matches!(&*node, NodeSpec::View { children, .. } if !children.is_empty()) {
                return Err(error(format!("set {id:?}: a view's children are not set")));
            }
            let target_slot = slot(root, index, &id)?;
            if matches!(&*node, NodeSpec::View { .. })
                && crate::list::might_wrap_rows(root, &target_slot)
            {
                changes.applied.touched |= Touched::LISTS;
            }
            let target = at_slot(root, &target_slot)
                .ok_or_else(|| error(format!("node {id:?} is not where the index has it")))?;
            if std::mem::discriminant(target) != std::mem::discriminant(&*node) {
                return Err(error(format!("set {id:?}: the node must keep its type")));
            }
            // A field that stays where it was keeps its place in the Tab order.
            if matches!(&*node, NodeSpec::Input { .. }) {
                changes.applied.fields.push(id.to_string());
            } else {
                changes.applied.touched |= Touched::of_node(target) | Touched::of_node(&node);
            }
            let same_kind = match (&*target, &*node) {
                (NodeSpec::View { props, children }, NodeSpec::View { props: new, .. }) => {
                    Subtree::own_view(props, children) == Subtree::own_view(new, children)
                }
                _ => true,
            };
            let old = match (target, *node) {
                (NodeSpec::View { props, .. }, NodeSpec::View { props: new, .. }) => {
                    NodeSpec::View {
                        props: std::mem::replace(props, new),
                        children: Vec::new(),
                    }
                }
                (target, new) => std::mem::replace(target, new),
            };
            changes.undo.push(Undo::Set {
                node: target_slot,
                old,
            });
            touch(index, &id, generation);
            if same_kind {
                changes.changed.push(id);
            } else {
                changes.reshaped.push(id);
            }
        }
    }
    Ok(())
}
