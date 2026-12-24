//! Keep each list's row heights and place in line with the tree.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use sumi::{px, ListAlignment, ListState};

use super::{count_new, find_rows, Place, Spacing, VirtualList, OVERDRAW};
use crate::patch::Document;
use crate::tree::NodeSpec;

/// Which row stands somewhere, by its id. A row without one is taken for
/// another whenever its list changes.
pub(super) type RowKey = Option<u64>;

pub(super) fn row_key(row: &NodeSpec) -> RowKey {
    row.key().map(|key| {
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        hasher.finish()
    })
}

/// Bring list state in line with `doc`: create state for new lists,
/// invalidate changed rows, and drop lists that left the tree. A row changed
/// when it differs from the one in `old`, the tree a whole one replaced;
/// after a patch (none), when its generation is newer than the last sync's.
pub(crate) fn sync(
    lists: &mut HashMap<String, VirtualList>,
    doc: &Document,
    old: Option<&NodeSpec>,
) {
    let mut found = Vec::new();
    collect(doc, &mut Vec::new(), &mut found);
    let mut before = Vec::new();
    if let Some(old) = old.filter(|_| !lists.is_empty()) {
        collect(old, &mut Vec::new(), &mut before);
    }
    let before: HashMap<&str, &[NodeSpec]> =
        before.iter().map(|list| (list.id, list.rows)).collect();
    let mut next = HashMap::with_capacity(found.len());
    for Found {
        id,
        rows,
        spacing,
        listened,
        place,
    } in found
    {
        let entry = match lists.remove(id) {
            Some(mut entry) => {
                // A list whose driver reads its offset counts all its rows,
                // as one it has scrolled does, from here on.
                entry.estimates |= listened;
                entry.place = Rc::new(place);
                if entry.spacing != spacing {
                    entry.state.reset(rows.len());
                    entry.counted.set(None);
                    entry.keys = rows.iter().map(row_key).collect();
                } else if old.is_some() || doc.subtree_generation(id) > entry.synced {
                    let before = before.get(id).copied();
                    update_rows(&mut entry, rows, before, doc);
                }
                entry.spacing = spacing;
                entry
            }
            None => {
                crate::trace::log(format_args!("virtual list {id}: {} rows", rows.len()));
                VirtualList {
                    state: ListState::new(rows.len(), ListAlignment::Top, px(OVERDRAW)),
                    keys: rows.iter().map(row_key).collect(),
                    place: Rc::new(place),
                    synced: 0,
                    spacing,
                    estimates: listened,
                    counted: Rc::default(),
                }
            }
        };
        let entry = VirtualList {
            synced: doc.generation(),
            ..entry
        };
        next.insert(id.to_string(), entry);
    }
    *lists = next;
}

fn update_rows(
    entry: &mut VirtualList,
    rows: &[NodeSpec],
    before: Option<&[NodeSpec]>,
    doc: &Document,
) {
    let (keys, synced, keeps) = (&entry.keys, entry.synced, entry.estimates);
    let same = |at: usize, now: usize| match before {
        Some(before) => before.get(at) == rows.get(now),
        None => {
            keys[at].is_some()
                && keys[at] == row_key(&rows[now])
                && rows[now]
                    .key()
                    .is_some_and(|key| doc.subtree_generation(key) <= synced)
        }
    };
    let Some(range) = invalidate_changed(&entry.state, keys.len(), rows.len(), same, keeps) else {
        return;
    };
    if keeps && range.came > range.went {
        count_new(&entry.state, &entry.counted);
    }
    let from = range.start;
    entry.keys.splice(
        from..from + range.went,
        rows[from..from + range.came].iter().map(row_key),
    );
}

/// A list found in the tree.
struct Found<'a> {
    id: &'a str,
    rows: &'a [NodeSpec],
    spacing: Spacing,
    /// Its driver listens to its offset (`onScroll`).
    listened: bool,
    place: Place,
}

fn collect<'a>(node: &'a NodeSpec, path: &mut Vec<usize>, out: &mut Vec<Found<'a>>) {
    let NodeSpec::View { props, children } = node else {
        return;
    };
    let list = props.id.as_deref().zip(find_rows(props, children));
    let mut below = children.as_slice();
    let depth = path.len();
    if let Some((id, (rows, spacing, wrappers))) = list {
        out.push(Found {
            id,
            rows,
            spacing,
            listened: props.on_scroll,
            place: Place {
                path: path.as_slice().into(),
                wrappers,
            },
        });
        // Lists inside the rows are found when walking the rows themselves.
        below = rows;
        path.extend(std::iter::repeat_n(0, wrappers));
    }
    for (index, child) in below.iter().enumerate() {
        path.push(index);
        collect(child, path, out);
        path.pop();
    }
    path.truncate(depth);
}

/// The rows a tree changed in a list: from row `start`, `went` of the old
/// rows gave way to `came` new ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Changed {
    start: usize,
    went: usize,
    came: usize,
}

/// Tell the list which rows changed: the range between the unchanged head
/// and tail of the rows, so cached heights survive for every row that did
/// not change (`same`: an old row against a new one). That range, when any did.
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
pub(super) fn invalidate_changed(
    state: &ListState,
    old: usize,
    new: usize,
    same: impl Fn(usize, usize) -> bool,
    keeps: bool,
) -> Option<Changed> {
    let shared = old.min(new);
    let prefix = (0..shared).take_while(|&row| same(row, row)).count();
    if prefix == old && old == new {
        return None;
    }
    let mut suffix = (1..=shared - prefix)
        .take_while(|&end| same(old - end, new - end))
        .count();
    // The first row has no gap above it; if it changed identity, re-measure
    // the row that becomes first as well.
    if prefix == 0 && suffix > 0 && suffix == shared {
        suffix -= 1;
    }
    let (went, came) = (old - prefix - suffix, new - prefix - suffix);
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
