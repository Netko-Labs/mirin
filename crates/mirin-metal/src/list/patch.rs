//! Refresh a few changed rows without comparing or cloning their neighbours.

use std::collections::HashMap;
use std::rc::Rc;

use super::{find_rows, sync, VirtualList};
use crate::tree::NodeSpec;

pub(crate) fn sync_patch(
    lists: &mut HashMap<String, VirtualList>,
    tree: &NodeSpec,
    applied: &crate::patch::Applied,
) {
    if sync_rows(lists, tree, &applied.set_slots).is_none() {
        sync(lists, tree);
    }
}

struct Update<'a> {
    id: &'a str,
    rows: &'a [NodeSpec],
    changed: Vec<usize>,
}

/// A set inside a nested list changes one row of each enclosing list.
/// Validate all paths before touching heights or the previous row copies.
pub(super) fn sync_rows(
    lists: &mut HashMap<String, VirtualList>,
    tree: &NodeSpec,
    slots: &[Vec<usize>],
) -> Option<()> {
    if slots.is_empty() {
        return None;
    }
    let mut updates: Vec<Update> = Vec::new();
    for path in slots {
        let mut node = tree;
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
                            || list.rows.len() != rows.len()
                            || row.key().is_none()
                            || row.key() != list.rows[at].key()
                        {
                            return None;
                        }
                        if *row != list.rows[at] {
                            if let Some(update) = updates.iter_mut().find(|u| u.id == id) {
                                update.changed.push(at);
                            } else {
                                updates.push(Update {
                                    id,
                                    rows,
                                    changed: vec![at],
                                });
                            }
                        }
                    }
                    (None, None) => {}
                    _ => return None,
                }
            }
            node = children.get(child)?;
        }
    }
    for Update {
        id,
        rows,
        mut changed,
    } in updates
    {
        // The map is unchanged since all entries were checked above.
        let list = lists.get_mut(id)?;
        changed.sort_unstable();
        changed.dedup();
        // Retain exactly the old height invalidation interval, including
        // rows between the ends. Only the changed copies need replacing.
        let start = *changed.first()?;
        let end = *changed.last()? + 1;
        if list.estimates {
            list.state.remeasure_items(start..end);
        } else {
            list.state.splice(start..end, end - start);
        }
        let kept = Rc::make_mut(&mut list.rows);
        for at in changed {
            kept[at] = rows[at].clone();
        }
    }
    Some(())
}
