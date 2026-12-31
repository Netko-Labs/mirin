//! The kept subtrees a patch changed, brought in line as it arrives, so that
//! a frame can draw those alone (`over.rs`). Only for a patch of sets, whose
//! way to each node is short: whatever else one does shows in a whole frame,
//! which brings what it renders in line itself (`Boundaries::bring`).

use sumi::{App, EntityId};

use super::Boundaries;
use crate::patch::{Applied, Document};
use crate::tree::NodeSpec;

/// The kept subtrees a patch of sets changed.
#[derive(Default)]
pub(crate) struct Bumped {
    /// Each with the version it is of now, as `boundary` gives it.
    pub(super) versions: Vec<(EntityId, u64)>,
    /// The innermost around each changed node: drawn anew, they are all that
    /// is.
    pub(super) innermost: Vec<EntityId>,
}

impl Boundaries {
    /// After a patch what left the tree goes, so that a node that comes back
    /// under its id is a new one. The subtrees changed, when each changed
    /// node is in one and nothing but their versions is new.
    pub(crate) fn sync_patch(
        &mut self,
        doc: &Document,
        applied: Option<&Applied>,
        cx: &mut App,
    ) -> Option<Bumped> {
        let Some(applied) = applied else {
            self.sync(None, doc, cx);
            return None;
        };
        if applied.left {
            self.forget_left(doc);
            return None;
        }
        if applied.set_slots.is_empty() {
            return None;
        }
        let mut bumped = Bumped::default();
        for path in &applied.set_slots {
            let innermost = self.bring_path(doc, path, &mut bumped.versions, cx)?;
            if !bumped.innermost.contains(&innermost) {
                bumped.innermost.push(innermost);
            }
        }
        Some(bumped)
    }

    /// Bring the views from the root to the node at `path` in line. The
    /// innermost kept one; `None` as well where a view became one that is
    /// kept or no longer is, or its traits changed: that concerns how the
    /// ones around it are drawn.
    fn bring_path(
        &mut self,
        doc: &Document,
        path: &[usize],
        versions: &mut Vec<(EntityId, u64)>,
        cx: &mut App,
    ) -> Option<EntityId> {
        let mut node: &NodeSpec = doc;
        let mut remaining = path.iter();
        let mut innermost = None;
        while let NodeSpec::View { props, children } = node {
            if let Some(id) = props.id.as_deref() {
                let before = self.get(id).map(|known| known.traits);
                self.bring(props, children, doc, cx);
                let now = self.get(id);
                if before != now.map(|known| known.traits) {
                    return None;
                }
                if let Some(known) = now {
                    let view = known.entity.entity_id();
                    innermost = Some(view);
                    let version = (view, known.drawn_version());
                    if !versions.contains(&version) {
                        versions.push(version);
                    }
                }
            }
            let Some(&index) = remaining.next() else {
                break;
            };
            node = children.get(index)?;
        }
        innermost
    }
}
