//! Refresh a few changed rows without comparing their neighbours.

use std::collections::HashMap;

use super::sync::row_key;
use super::{find_rows, sync, VirtualList};
use crate::patch::Document;
use crate::tree::NodeSpec;

pub(crate) fn sync_patch(
    lists: &mut HashMap<String, VirtualList>,
    doc: &Document,
    applied: &crate::patch::Applied,
    old: Option<&NodeSpec>,
) {
    if sync_rows(lists, doc, &applied.set_slots).is_none() {
        sync(lists, doc, old);
    }
}

/// The nodes at `slots` were set, and nothing else changed.
pub(crate) fn sync_set(
    lists: &mut HashMap<String, VirtualList>,
    doc: &Document,
    slots: &[Vec<usize>],
) {
    if sync_rows(lists, doc, slots).is_none() {
        sync(lists, doc, None);
    }
}

struct Update<'a> {
    id: &'a str,
    changed: Vec<usize>,
}

/// A set inside a nested list changes one row of each enclosing list.
/// Validate all paths before touching heights.
pub(super) fn sync_rows(
    lists: &mut HashMap<String, VirtualList>,
    doc: &Document,
    slots: &[Vec<usize>],
) -> Option<()> {
    if slots.is_empty() {
        return None;
    }
    let mut updates: Vec<Update> = Vec::new();
    for path in slots {
        let mut node: &NodeSpec = doc;
        for (depth, &child) in path.iter().enumerate() {
            let NodeSpec::View { props, children } = node else {
                return None;
            };
            if props.scroll {
                let id = props.id.as_deref()?;
                match (lists.get(id), find_rows(props, children)) {
                    (Some(list), Some((rows, spacing, wrappers))) => {
                        let at = *path.get(depth + wrappers)?;
                        let row = rows.get(at)?;
                        if list.spacing != spacing
                            || list.keys.len() != rows.len()
                            || row.key().is_none()
                            || row_key(row) != list.keys[at]
                        {
                            return None;
                        }
                        if let Some(update) = updates.iter_mut().find(|u| u.id == id) {
                            update.changed.push(at);
                        } else {
                            updates.push(Update {
                                id,
                                changed: vec![at],
                            });
                        }
                    }
                    (None, None) => {}
                    _ => return None,
                }
            }
            node = children.get(child)?;
        }
    }
    for Update { id, changed } in updates {
        // The map is unchanged since all entries were checked above.
        let list = lists.get_mut(id)?;
        // The same height invalidation interval as a full sync, including
        // rows between the ends.
        let start = *changed.iter().min()?;
        let end = *changed.iter().max()? + 1;
        if list.estimates {
            list.state.remeasure_items(start..end);
        } else {
            list.state.splice(start..end, end - start);
        }
        list.synced = doc.generation();
    }
    Some(())
}
