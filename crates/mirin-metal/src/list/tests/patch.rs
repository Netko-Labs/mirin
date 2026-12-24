use super::{holds_the_trees_rows, kept, measure, scroll_view, view};
use crate::list::{patch::sync_rows, sync, sync_patch};
use crate::patch::{Document, PatchOp, Touched};
use crate::tree::{NodeSpec, TextProps, ViewProps};
use std::collections::HashMap;

fn label(id: &str, value: &str) -> NodeSpec {
    NodeSpec::Text {
        props: TextProps {
            id: Some(id.to_string()),
            ..Default::default()
        },
        children: vec![value.to_string()],
    }
}

fn container(id: &str) -> ViewProps {
    ViewProps {
        id: Some(id.to_string()),
        ..Default::default()
    }
}

fn table(id: &str) -> NodeSpec {
    let rows = (0..80)
        .map(|i| {
            view(
                container(&format!("{id}-row-{i}")),
                vec![label(&format!("{id}-{i}"), "old")],
            )
        })
        .collect();
    view(
        ViewProps {
            id: Some(id.to_string()),
            ..scroll_view()
        },
        vec![view(container(&format!("{id}-wrap")), rows)],
    )
}

fn write(id: &str) -> PatchOp {
    PatchOp::Set {
        id: id.to_string(),
        node: Box::new(label(id, "new")),
    }
}

#[test]
fn a_patch_can_change_descendants_in_separate_and_nested_lists() {
    let mut outer = (0..70)
        .map(|i| label(&format!("outside-{i}"), "row"))
        .collect::<Vec<_>>();
    outer[30] = table("inside");
    let first = view(scroll_view(), outer);
    let mut doc = Document::new(view(
        container("root"),
        vec![first, table("second"), label("title", "old")],
    ));
    let mut lists = HashMap::new();
    sync(&mut lists, &doc, None);
    assert_eq!(lists.len(), 3);
    measure(&lists);
    let applied = doc
        .apply(vec![
            write("inside-79"),
            write("second-0"),
            write("title"),
            write("inside-4"),
        ])
        .unwrap();
    assert_eq!(applied.set_slots.len(), 4);
    assert!(sync_rows(&mut lists, &doc, &applied.set_slots).is_some());
    for (id, keeps) in [("list", 69), ("inside", 80 - 76), ("second", 79)] {
        assert_eq!(kept(&lists, id), keeps, "{id}");
        holds_the_trees_rows(&lists, id, &doc);
    }
}

#[test]
fn changing_only_a_wrapper_can_create_or_remove_the_first_list() {
    let mut doc = Document::new(table("jobs"));
    let mut lists = HashMap::new();
    sync(&mut lists, &doc, None);
    let wrap = |color: Option<&str>, gap: f32| PatchOp::Set {
        id: "jobs-wrap".to_string(),
        node: Box::new(view(
            ViewProps {
                background: color.map(str::to_string),
                gap,
                ..container("jobs-wrap")
            },
            vec![],
        )),
    };
    let remove = doc.apply(vec![wrap(Some("#111111"), 0.)]).unwrap();
    assert!(remove.touched.contains(Touched::LISTS));
    assert!(remove.set_slots.is_empty());
    sync_patch(&mut lists, &doc, &remove, None);
    assert!(lists.is_empty());
    let create = doc.apply(vec![wrap(None, 4.)]).unwrap();
    assert!(create.touched.contains(Touched::LISTS));
    sync_patch(&mut lists, &doc, &create, None);
    assert_eq!(lists["jobs"].spacing.gap, 4.);
    holds_the_trees_rows(&lists, "jobs", &doc);
}
