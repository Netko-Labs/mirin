//! Update retained versions by path when a patch leaves every retention rule intact.

use super::{Boundaries, Traits};
use crate::patch::{Applied, Document};
use crate::tree::NodeSpec;
use sumi::{App, EntityId};

/// The kept subtrees a patch of sets changed.
#[derive(Default)]
pub(crate) struct Bumped {
    /// Each with the version it is of now, as `boundary` gives it.
    pub(super) versions: Vec<(EntityId, u64)>,
    /// The innermost around each changed node: drawn anew, they are all that
    /// is. `None`: a changed node is in none.
    pub(super) innermost: Option<Vec<EntityId>>,
}

impl Boundaries {
    /// The subtrees changed, when nothing but their versions did.
    pub(crate) fn sync_patch(
        &mut self,
        doc: &Document,
        applied: Option<&Applied>,
        cx: &mut App,
    ) -> Option<Bumped> {
        if !super::enabled() {
            return None;
        }
        if let Some(applied) = applied {
            if let Some(bumped) = self.bump_paths(doc, &applied.set_slots) {
                self.synced = doc.generation();
                return Some(bumped);
            }
        }
        // Structural edits, changed traits, a missing path or a rollback.
        self.sync(None, doc, applied.is_some(), cx);
        None
    }

    /// Document only provides paths for sets with stable ids, types, child
    /// lists and list membership. The node counts are consequently unchanged.
    /// Check every changed view's local traits before changing any version.
    fn bump_paths(&mut self, doc: &Document, slots: &[Vec<usize>]) -> Option<Bumped> {
        if slots.is_empty() || self.synced.checked_add(1) != Some(doc.generation()) {
            return None;
        }
        let root: &NodeSpec = doc;
        for path in slots {
            let mut target = root;
            for &index in path {
                let NodeSpec::View { children, .. } = target else {
                    return None;
                };
                target = children.get(index)?;
            }
            if let NodeSpec::View { props, children } = target {
                let before = self.walks.get(props.id.as_deref()?)?;
                if before.own != Traits::of_view(props, children) {
                    return None;
                }
            }
        }

        let previous = self.next;
        let mut bumped = Bumped {
            versions: Vec::new(),
            innermost: Some(Vec::new()),
        };
        for path in slots {
            let mut node = root;
            let mut remaining = path.iter();
            let mut innermost = None;
            while let NodeSpec::View { props, children } = node {
                if let Some(boundary) = props.id.as_deref().and_then(|id| self.map.get_mut(id)) {
                    // Several sets can share ancestors. Change each only once.
                    let view = boundary.entity.entity_id();
                    if boundary.version <= previous {
                        self.next += 1;
                        boundary.version = self.next;
                        bumped.versions.push((view, boundary.drawn_version()));
                    }
                    innermost = Some(view);
                }
                let Some(&index) = remaining.next() else {
                    break;
                };
                node = &children[index];
            }
            match (innermost, &mut bumped.innermost) {
                (Some(view), Some(views)) if !views.contains(&view) => views.push(view),
                (Some(_), _) => {}
                (None, _) => bumped.innermost = None,
            }
        }
        Some(bumped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::parse_patch;
    use crate::tree::parse_tree;
    use sumi::TestAppContext;

    fn document() -> Document {
        Document::new(
            parse_tree(
                r#"{"type":"view","props":{"id":"root"},"children":[
            {"type":"view","props":{"id":"left"},"children":[
              {"type":"text","props":{"id":"a"},"children":["a"]},
              {"type":"view","props":{"id":"b"}},
              {"type":"view","props":{"id":"c"}}]},
            {"type":"view","props":{"id":"right"},"children":[
              {"type":"text","props":{"id":"d"},"children":["d"]},
              {"type":"view","props":{"id":"e"}},
              {"type":"view","props":{"id":"f"}}]}]}"#,
            )
            .expect("two rows"),
        )
    }

    fn apply(doc: &mut Document, ops: &str) -> Applied {
        let patch = parse_patch(&format!(r#"{{"patch":[{ops}]}}"#)).expect("well-formed patch");
        doc.apply(patch).expect("patch succeeds")
    }

    fn agrees_with_new_tree(kept: &Boundaries, doc: &Document, cx: &mut App) {
        let mut fresh = Boundaries::default();
        fresh.sync(None, doc, false, cx);
        assert_eq!(kept.map.len(), fresh.map.len());
        assert_eq!(kept.synced, fresh.synced);
        for (id, entry) in &fresh.map {
            assert_eq!(kept.map[id].traits, entry.traits, "{id}");
        }
        for (id, walk) in &fresh.walks {
            assert_eq!(kept.walks[id], *walk, "{id}");
        }
    }

    #[sumi::test]
    fn repeated_sets_touch_the_ancestor_chain_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut doc = document();
            let mut kept = Boundaries::default();
            kept.sync(None, &doc, false, cx);
            let previous = kept.next;
            let right = kept.map["right"].version;
            let left_group = kept.map["left"].group;
            let sets = apply(&mut doc, r##"
                {"op":"set","id":"a","node":{"type":"text","props":{"id":"a"},"children":["x"]}},
                {"op":"set","id":"b","node":{"type":"view","props":{"id":"b","width":40}}},
                {"op":"set","id":"b","node":{"type":"view","props":{"id":"b","width":10}}},
                {"op":"set","id":"left","node":{"type":"view","props":{"id":"left","background":"#eeeeee"}}}"##);
            assert_eq!(sets.set_slots.len(), 4);
            kept.sync_patch(&doc, Some(&sets), cx);
            assert_eq!(kept.next, previous + 2);
            assert!(kept.map["root"].version > previous);
            assert!(kept.map["left"].version > previous);
            assert_eq!(kept.map["left"].group, left_group);
            assert_eq!(kept.map["right"].version, right);
            agrees_with_new_tree(&kept, &doc, cx);
        });
    }

    #[sumi::test]
    fn changed_traits_moves_and_failed_patches_recover(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut doc = document();
            let mut kept = Boundaries::default();
            kept.sync(None, &doc, false, cx);
            for ops in [
                r#"{"op":"set","id":"e","node":{"type":"view","props":{"id":"e","width":12}}},
                   {"op":"set","id":"c","node":{"type":"view","props":{"id":"c","onHover":true}}}"#,
                r#"{"op":"set","id":"c","node":{"type":"view","props":{"id":"c","onLayout":true}}}"#,
                r#"{"op":"set","id":"b","node":{"type":"view","props":{"id":"b","focusable":true}}}"#,
                r#"{"op":"move","id":"b","parent":"right"}"#,
                r#"{"op":"set","id":"b","node":{"type":"view","props":{"id":"b"}}}"#,
                r#"{"op":"move","id":"b","parent":"left","before":"c"}"#,
            ] {
                let patch = apply(&mut doc, ops);
                let before = kept.next;
                assert!(kept.bump_paths(&doc, &patch.set_slots).is_none());
                assert_eq!(kept.next, before, "failed checks leave all versions intact");
                kept.sync_patch(&doc, Some(&patch), cx);
                agrees_with_new_tree(&kept, &doc, cx);
            }
            let bad = parse_patch(r#"{"patch":[
                {"op":"set","id":"c","node":{"type":"view","props":{"id":"c","focusable":true}}},
                {"op":"remove","id":"missing"}]}"#).expect("well-formed patch");
            assert!(doc.apply(bad).is_err());
            kept.sync_patch(&doc, None, cx);
            agrees_with_new_tree(&kept, &doc, cx);
            let sets = apply(&mut doc, r#"{"op":"set","id":"b","node":{"type":"view","props":{"id":"b","height":30}}}"#);
            kept.sync_patch(&doc, Some(&sets), cx);
            agrees_with_new_tree(&kept, &doc, cx);
        });
    }
}
