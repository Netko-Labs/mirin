//! The table after patches: an entry brought in line as its subtree is
//! rendered is what a table made for the same tree has.

use sumi::{App, EntityId, TestAppContext};

use super::*;
use crate::patch::parse_patch;
use crate::tree::parse_tree;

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

/// A frame's worth: every view under `node`, or only the ones named.
fn render(kept: &mut Boundaries, doc: &Document, node: &NodeSpec, only: &[&str], cx: &mut App) {
    if let NodeSpec::View { props, children } = node {
        if only.is_empty() || only.contains(&props.id.as_deref().expect("an id")) {
            kept.bring(props, children, doc, cx);
        }
        for child in children {
            render(kept, doc, child, only, cx);
        }
    }
}

fn patch(kept: &mut Boundaries, doc: &mut Document, ops: &str, cx: &mut App) {
    let patch = parse_patch(&format!(r#"{{"patch":[{ops}]}}"#)).expect("well-formed patch");
    let applied = doc.apply(patch).ok();
    kept.sync_patch(doc, applied.as_ref(), cx);
}

fn agrees_with_new_tree(kept: &mut Boundaries, doc: &Document, cx: &mut App) {
    let told: Vec<_> = ["root", "left", "right"]
        .map(|id| kept.group(id, doc))
        .into_iter()
        .collect();
    render(kept, doc, doc, &[], cx);
    let mut fresh = Boundaries::default();
    fresh.sync(None, doc, cx);
    let mut ids: Vec<&NodeId> = kept.map.keys().collect();
    let mut expected: Vec<&NodeId> = fresh.map.keys().collect();
    ids.sort_by_key(|id| id.as_str());
    expected.sort_by_key(|id| id.as_str());
    assert!(
        ids == expected,
        "{} kept, {} fresh",
        ids.len(),
        expected.len()
    );
    for (id, entry) in &fresh.map {
        assert_eq!(kept.map[id].traits, entry.traits, "{}", id.as_str());
    }
    let groups = ["root", "left", "right"].map(|id| kept.get(id).map(|entry| entry.group));
    assert_eq!(told, groups, "the group told is the one it has");
}

fn identity(kept: &Boundaries, id: &str) -> (u64, u64, EntityId) {
    let entry = kept.get(id).expect("a kept subtree");
    (entry.version, entry.group, entry.entity.entity_id())
}

#[sumi::test]
fn a_change_reaches_the_subtrees_around_it_alone(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut doc = document();
        let mut kept = Boundaries::default();
        kept.sync(None, &doc, cx);
        let before = ["root", "left", "right"].map(|id| identity(&kept, id));
        patch(&mut kept, &mut doc, r##"
            {"op":"set","id":"a","node":{"type":"text","props":{"id":"a"},"children":["x"]}},
            {"op":"set","id":"b","node":{"type":"view","props":{"id":"b","width":40}}},
            {"op":"set","id":"b","node":{"type":"view","props":{"id":"b","width":10}}},
            {"op":"set","id":"left","node":{"type":"view","props":{"id":"left","background":"#eeeeee"}}}"##, cx);
        render(&mut kept, &doc, &doc, &[], cx);
        let after = ["root", "left", "right"].map(|id| identity(&kept, id));
        assert!(after[0].0 > before[0].0 && after[1].0 > before[1].0);
        assert_eq!((after[0].1, after[0].2), (before[0].1, before[0].2));
        assert_eq!((after[1].1, after[1].2), (before[1].1, before[1].2));
        assert_eq!(after[2], before[2]);
        render(&mut kept, &doc, &doc, &[], cx);
        assert_eq!(after, ["root", "left", "right"].map(|id| identity(&kept, id)));
        agrees_with_new_tree(&mut kept, &doc, cx);
    });
}

#[sumi::test]
fn an_entry_seen_late_is_what_a_new_tree_has(cx: &mut TestAppContext) {
    let steps = [
        r#"{"op":"set","id":"e","node":{"type":"view","props":{"id":"e","width":12}}},
           {"op":"set","id":"c","node":{"type":"view","props":{"id":"c","onHover":true}}}"#,
        r#"{"op":"set","id":"c","node":{"type":"view","props":{"id":"c","onLayout":true}}}"#,
        r#"{"op":"set","id":"b","node":{"type":"view","props":{"id":"b","focusable":true}}}"#,
        r#"{"op":"move","id":"b","parent":"right"}"#,
        r#"{"op":"set","id":"a","node":{"type":"text","props":{"id":"a"},"children":["y"]}},
           {"op":"set","id":"b","node":{"type":"view","props":{"id":"b"}}}"#,
        r#"{"op":"move","id":"b","parent":"left","before":"c"}"#,
        r#"{"op":"insert","parent":"e","node":{"type":"view","props":{"id":"g"},"children":[
             {"type":"input","props":{"id":"h"}}]}}"#,
        r#"{"op":"remove","id":"g"},{"op":"remove","id":"f"}"#,
        r#"{"op":"set","id":"c","node":{"type":"view","props":{"id":"c","focusable":true}}},
           {"op":"remove","id":"missing"}"#,
        r#"{"op":"set","id":"b","node":{"type":"view","props":{"id":"b","height":30}}}"#,
    ];
    // What frames between the patches rendered must make no difference.
    for only in [&["nothing"][..], &["root"], &["right", "e"], &["left"], &[]] {
        for looked_at in 0..steps.len() {
            cx.update(|cx| {
                let mut doc = document();
                let mut kept = Boundaries::default();
                kept.sync(None, &doc, cx);
                for (at, step) in steps.iter().enumerate() {
                    patch(&mut kept, &mut doc, step, cx);
                    if at >= looked_at {
                        agrees_with_new_tree(&mut kept, &doc, cx);
                    } else {
                        render(&mut kept, &doc, &doc, only, cx);
                    }
                }
            });
        }
    }
}

#[sumi::test]
fn a_subtree_that_left_and_came_back_is_a_new_one(cx: &mut TestAppContext) {
    let right = r#"{"op":"insert","parent":"root","node":{"type":"view","props":{"id":"right"},"children":[
          {"type":"text","props":{"id":"d"},"children":["d"]},
          {"type":"view","props":{"id":"e"}},{"type":"view","props":{"id":"f"}}]}}"#;
    let remove = r#"{"op":"remove","id":"right"}"#;
    cx.update(|cx| {
        let mut doc = document();
        let mut kept = Boundaries::default();
        kept.sync(None, &doc, cx);
        // No frame between the two: nothing asked for it while it was gone.
        let before = identity(&kept, "right");
        patch(&mut kept, &mut doc, remove, cx);
        assert!(kept.get("right").is_none() && kept.group("right", &doc).is_none());
        patch(&mut kept, &mut doc, right, cx);
        assert!(kept.get("right").is_none());
        render(&mut kept, &doc, &doc, &[], cx);
        let after = identity(&kept, "right");
        assert!(after.0 > before.0 && after.1 != before.1 && after.2 != before.2);

        // A group told of before a frame rendered it goes with it too.
        patch(&mut kept, &mut doc, remove, cx);
        patch(&mut kept, &mut doc, right, cx);
        let told = kept.group("right", &doc);
        assert!(told.is_some() && told != Some(after.1));
        patch(&mut kept, &mut doc, remove, cx);
        patch(&mut kept, &mut doc, right, cx);
        assert_ne!(kept.group("right", &doc), told);

        // Out and in with one patch: drawn anew, whatever it was.
        render(&mut kept, &doc, &doc, &[], cx);
        let before = identity(&kept, "right");
        patch(&mut kept, &mut doc, &format!("{remove},{right}"), cx);
        render(&mut kept, &doc, &doc, &[], cx);
        assert!(identity(&kept, "right").0 > before.0);
        agrees_with_new_tree(&mut kept, &doc, cx);
    });
}
