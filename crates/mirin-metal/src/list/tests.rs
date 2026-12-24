mod patch;

use std::collections::HashMap;

use super::patch::sync_rows;
use super::sync::row_key;
use super::*;
use crate::patch::{Document, PatchOp};

fn text(value: &str) -> NodeSpec {
    NodeSpec::Text {
        props: Default::default(),
        children: vec![value.to_string()],
    }
}

fn rows(values: &[&str]) -> Vec<NodeSpec> {
    values.iter().map(|value| text(value)).collect()
}

fn view(props: ViewProps, children: Vec<NodeSpec>) -> NodeSpec {
    NodeSpec::View {
        props: Box::new(props),
        children,
    }
}

fn scroll_view() -> ViewProps {
    ViewProps {
        id: Some("list".into()),
        scroll: true,
        padding: 4.0,
        ..ViewProps::default()
    }
}

/// Give every row the lists hold a height, to see which lose it.
fn measure(lists: &HashMap<String, VirtualList>) {
    for list in lists.values() {
        let _ = list.state.clone().with_uniform_item_height(px(10.0));
    }
}

/// How many rows of list `id` still have the height `measure` gave them.
fn kept(lists: &HashMap<String, VirtualList>, id: &str) -> usize {
    (f32::from(lists[id].state.max_offset_for_scrollbar().y) / 10.0) as usize
}

/// The rows a list holds heights for and draws are the tree's.
fn holds_the_trees_rows(lists: &HashMap<String, VirtualList>, id: &str, doc: &Document) {
    let list = &lists[id];
    let rows = list.place.rows(id, doc, doc.tree());
    assert_eq!(list.keys, rows.iter().map(row_key).collect::<Vec<_>>());
    assert_eq!(list.state.item_count(), rows.len());
}

#[test]
fn direct_sets_change_the_rows_a_full_sync_would() {
    let row = |id: &str, height: f32| {
        view(
            ViewProps {
                id: Some(id.to_owned()),
                height: Some(height),
                ..ViewProps::default()
            },
            Vec::new(),
        )
    };
    let set = |id: &str, height| PatchOp::Set {
        id: id.to_owned(),
        node: Box::new(row(id, height)),
    };
    let rows: Vec<_> = (0..80).map(|i| row(&i.to_string(), 30.0)).collect();
    let mut doc = Document::new(view(scroll_view(), rows));
    let (mut direct, mut full) = (HashMap::new(), HashMap::new());
    sync(&mut direct, &doc, None);
    sync(&mut full, &doc, None);
    measure(&direct);
    measure(&full);
    // Reverse order and a repeated ID.
    let applied = doc
        .apply(vec![set("60", 44.0), set("9", 22.0), set("9", 25.0)])
        .unwrap();
    assert!(sync_rows(&mut direct, &doc, &applied.set_slots).is_some());
    sync(&mut full, &doc, None);
    assert_eq!((kept(&direct, "list"), kept(&full, "list")), (28, 28));
    holds_the_trees_rows(&direct, "list", &doc);
    // Again, with nothing new: neither forgets a height.
    sync(&mut direct, &doc, None);
    sync(&mut full, &doc, None);
    assert_eq!((kept(&direct, "list"), kept(&full, "list")), (28, 28));

    // Verify the entire batch before touching any row. A stale path must fall back.
    measure(&direct);
    let changed = doc.apply(vec![set("1", 45.0), set("3", 35.0)]).unwrap();
    assert!(sync_rows(&mut direct, &doc, &[vec![1], vec![100]]).is_none());
    assert_eq!(kept(&direct, "list"), 80);
    sync_patch(&mut direct, &doc, &changed, None);
    assert_eq!(kept(&direct, "list"), 77);

    // Structural changes, a large batch, or a change on the scroll container fall back.
    measure(&direct);
    let moved = doc
        .apply(vec![PatchOp::Move {
            id: "79".to_string(),
            parent: "list".to_string(),
            before: Some("75".to_string()),
        }])
        .unwrap();
    assert!(moved.set_slots.is_empty());
    sync_patch(&mut direct, &doc, &moved, None);
    holds_the_trees_rows(&direct, "list", &doc);
    assert_eq!(kept(&direct, "list"), 75);
    let many = doc.apply(vec![set("3", 35.0); 9]).unwrap();
    assert!(many.set_slots.is_empty());
    let scroll = doc.apply(vec![set("list", 14.0)]).unwrap();
    assert!(scroll.set_slots.is_empty());
    sync_patch(&mut direct, &doc, &scroll, None);
    assert!(direct.is_empty());
}

#[test]
fn finds_rows_through_layout_only_wrappers() {
    let many: Vec<NodeSpec> = (0..80).map(|i| text(&i.to_string())).collect();
    let wrapper = ViewProps {
        padding: 16.0,
        gap: 2.0,
        ..ViewProps::default()
    };
    let children = vec![view(wrapper, many.clone())];
    let props = scroll_view();
    let (rows, spacing, depth) = find_rows(&props, &children).expect("virtualizes");
    assert_eq!(depth, 1);
    assert_eq!(rows.len(), 80);
    assert_eq!((spacing.left, spacing.top, spacing.gap), (20.0, 20.0, 2.0));
}

#[test]
fn a_styled_wrapper_or_a_short_list_does_not_virtualize() {
    let many: Vec<NodeSpec> = (0..80).map(|i| text(&i.to_string())).collect();
    let styled = ViewProps {
        background: Some("#ffffff".into()),
        ..ViewProps::default()
    };
    let children = vec![view(styled, many)];
    assert!(find_rows(&scroll_view(), &children).is_none());
    let few: Vec<NodeSpec> = (0..10).map(|i| text(&i.to_string())).collect();
    assert!(find_rows(&scroll_view(), &few).is_none());
}

/// Building one of the others starts something: a load, a field's state.
#[test]
fn a_row_with_an_image_or_state_of_its_own_does_more_than_show() {
    let row = |child: NodeSpec| view(ViewProps::default(), vec![text("name"), child]);
    let image = NodeSpec::Image {
        props: Default::default(),
    };
    let focusable = ViewProps {
        focusable: true,
        ..ViewProps::default()
    };
    assert!(only_shows(&row(text("size"))));
    assert!(!only_shows(&row(image)));
    assert!(!only_shows(&row(view(focusable, Vec::new()))));
}

#[test]
fn a_list_holds_the_trees_rows_however_they_changed() {
    let names = |range: std::ops::Range<usize>| -> Vec<String> {
        range.map(|index| format!("row {index}")).collect()
    };
    let tree = |names: &[String]| {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        view(scroll_view(), rows(&names))
    };
    let mut lists = HashMap::new();
    let first = names(0..100);
    let mut doc = Document::new(tree(&first));
    sync(&mut lists, &doc, None);
    // A row in the middle changes, rows come at the end, rows leave the
    // start, and everything changes at once.
    let mut changed = first.clone();
    changed[40] = "another".into();
    let grown = [changed.clone(), names(100..130)].concat();
    let shrunk = grown[20..].to_vec();
    let other = names(500..570);
    for (now, keeps) in [(changed, 99), (grown, 100), (shrunk, 109), (other, 0)] {
        measure(&lists);
        let old = Rc::clone(doc.tree());
        doc.replace(tree(&now));
        sync(&mut lists, &doc, Some(&old));
        holds_the_trees_rows(&lists, "list", &doc);
        assert_eq!(kept(&lists, "list"), keeps);
    }
}

#[test]
fn a_patch_that_fails_leaves_every_height() {
    let row = |i: usize| {
        let props = ViewProps {
            id: Some(format!("row{i}")),
            ..ViewProps::default()
        };
        view(props, Vec::new())
    };
    let mut doc = Document::new(view(scroll_view(), (0..80).map(row).collect()));
    let mut lists = HashMap::new();
    sync(&mut lists, &doc, None);
    measure(&lists);
    let set = PatchOp::Set {
        id: "row4".into(),
        node: Box::new(row(4)),
    };
    let missing = PatchOp::Remove {
        id: "missing".into(),
    };
    assert!(doc.apply(vec![set, missing]).is_err());
    let old = Rc::clone(doc.tree());
    sync(&mut lists, &doc, Some(&old));
    assert_eq!(kept(&lists, "list"), 80);
}

/// A patch elsewhere shifts a list without bringing it in line again.
#[test]
fn a_list_finds_its_rows_after_a_sibling_came_before_it() {
    let id = |id: &str| ViewProps {
        id: Some(id.into()),
        ..ViewProps::default()
    };
    let row = |i: usize| view(id(&format!("row{i}")), Vec::new());
    let list = view(
        scroll_view(),
        vec![view(id("wrap"), (0..80).map(row).collect())],
    );
    let mut doc = Document::new(view(id("root"), vec![list]));
    let mut lists = HashMap::new();
    sync(&mut lists, &doc, None);
    doc.apply(vec![PatchOp::Insert {
        parent: "root".into(),
        before: Some("list".into()),
        node: Box::new(view(id("before"), Vec::new())),
    }])
    .unwrap();
    holds_the_trees_rows(&lists, "list", &doc);
}

/// What a selection change costs a long list (`cargo test --release
/// --lib list::tests::what_a_changed_row_costs -- --ignored --nocapture`).
#[test]
#[ignore = "a measurement, not a check"]
fn what_a_changed_row_costs_a_long_list() {
    const ROWS: usize = 5000;
    let row = |index: usize, lit: bool| {
        let props = ViewProps {
            id: Some(format!("row{index}")),
            height: Some(26.0),
            background: lit.then(|| "#1e3a8a".to_string()),
            ..ViewProps::default()
        };
        view(props, Vec::new())
    };
    let mut doc = Document::new(view(
        scroll_view(),
        (0..ROWS).map(|index| row(index, false)).collect(),
    ));
    let mut lists = HashMap::new();
    let time = |what: &str, run: &mut dyn FnMut()| {
        let rounds = 200;
        let started = std::time::Instant::now();
        for _ in 0..rounds {
            run();
        }
        let micros = started.elapsed().as_secs_f64() * 1e6 / f64::from(rounds);
        println!("{what}: {micros:.1} us");
    };
    time("a new list", &mut || {
        lists.clear();
        sync(&mut lists, &doc, None);
    });
    measure(&lists);
    let mut lit = false;
    time("one row changed, the patch and the list", &mut || {
        lit = !lit;
        let set = PatchOp::Set {
            id: "row2500".into(),
            node: Box::new(row(2500, lit)),
        };
        let applied = doc.apply(vec![set]).unwrap();
        sync_patch(&mut lists, &doc, &applied, None);
    });
    time(
        "nothing of the list changed, every list looked at",
        &mut || {
            sync(&mut lists, &doc, None);
        },
    );
}
