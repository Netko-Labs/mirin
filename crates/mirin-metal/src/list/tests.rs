mod patch;

use super::patch::sync_rows;
use super::*;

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

#[test]
fn direct_sets_keep_the_same_rows_as_a_full_sync_and_leave_a_held_frame_alone() {
    use crate::patch::{Document, PatchOp};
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
    let initial: Vec<_> = (0..80).map(|i| row(&i.to_string(), 30.0)).collect();
    let mut doc = Document::new(view(scroll_view(), initial.clone()));
    let mut lists = HashMap::new();
    sync(&mut lists, &doc);
    let frame = Rc::clone(&lists["list"].rows);
    // Reverse order and a repeated ID. Use the final document, once per changed row.
    let applied = doc
        .apply(vec![set("79", 44.0), set("0", 22.0), set("0", 25.0)])
        .unwrap();
    assert!(sync_rows(&mut lists, &doc, &applied.set_slots).is_some());
    let mut reference = HashMap::new();
    sync(&mut reference, &doc);
    assert_eq!(lists["list"].rows, reference["list"].rows);
    assert_eq!(*frame, initial);
    // Verify the entire batch before touching any row. A stale path must fall back.
    let changed = doc.apply(vec![set("1", 45.0), set("3", 35.0)]).unwrap();
    assert!(sync_rows(&mut lists, &doc, &[vec![1], vec![100]]).is_none());
    assert_eq!(lists["list"].rows, reference["list"].rows);
    sync_patch(&mut lists, &doc, &changed);
    sync(&mut reference, &doc);
    assert_eq!(lists["list"].rows, reference["list"].rows);
    // Structural changes, a large batch, or a change on the scroll container fall back.
    let moved = doc
        .apply(vec![PatchOp::Move {
            id: "79".to_string(),
            parent: "list".to_string(),
            before: Some("0".to_string()),
        }])
        .unwrap();
    assert!(moved.set_slots.is_empty());
    sync_patch(&mut lists, &doc, &moved);
    sync(&mut reference, &doc);
    assert_eq!(lists["list"].rows, reference["list"].rows);
    let many = doc.apply(vec![set("3", 35.0); 9]).unwrap();
    assert!(many.set_slots.is_empty());
    let scroll = doc.apply(vec![set("list", 14.0)]).unwrap();
    assert!(scroll.set_slots.is_empty());
    sync_patch(&mut lists, &doc, &scroll);
    assert!(lists.is_empty());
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

#[test]
fn unchanged_rows_keep_their_state() {
    let state = ListState::new(3, ListAlignment::Top, px(0.0));
    invalidate_changed(
        &state,
        &rows(&["a", "b", "c"]),
        &rows(&["a", "b", "c"]),
        false,
    );
    assert_eq!(state.item_count(), 3);
}

#[test]
fn appended_and_removed_rows_change_the_count() {
    let state = ListState::new(3, ListAlignment::Top, px(0.0));
    invalidate_changed(
        &state,
        &rows(&["a", "b", "c"]),
        &rows(&["a", "b", "c", "d"]),
        false,
    );
    assert_eq!(state.item_count(), 4);
    invalidate_changed(
        &state,
        &rows(&["a", "b", "c", "d"]),
        &rows(&["b", "c", "d"]),
        false,
    );
    assert_eq!(state.item_count(), 3);
    invalidate_changed(
        &state,
        &rows(&["b", "c", "d"]),
        &rows(&["b", "x", "d"]),
        false,
    );
    assert_eq!(state.item_count(), 3);
}

#[test]
fn a_list_holds_the_trees_rows_however_they_changed() {
    let tree = |names: &[String]| {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        view(scroll_view(), rows(&names))
    };
    let names = |range: std::ops::Range<usize>| -> Vec<String> {
        range.map(|index| format!("row {index}")).collect()
    };
    let mut lists = HashMap::new();
    let first = names(0..100);
    sync(&mut lists, &tree(&first));
    // A row in the middle changes, rows come at the end, rows leave the
    // start, and everything changes at once.
    let mut changed = first.clone();
    changed[40] = "another".into();
    let grown = [changed.clone(), names(100..130)].concat();
    let shrunk = grown[20..].to_vec();
    let other = names(500..570);
    for now in [changed, grown, shrunk, other] {
        sync(&mut lists, &tree(&now));
        let list = &lists["list"];
        let wanted: Vec<&str> = now.iter().map(String::as_str).collect();
        assert_eq!(*list.rows, rows(&wanted));
        assert_eq!(list.state.item_count(), now.len());
    }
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
        view(props, vec![text(&format!("note-{index}.txt"))])
    };
    let plain: Vec<NodeSpec> = (0..ROWS).map(|index| row(index, false)).collect();
    let one: Vec<NodeSpec> = (0..ROWS).map(|index| row(index, index == 2500)).collect();
    let all: Vec<NodeSpec> = (0..ROWS).map(|index| row(index, true)).collect();
    let state = ListState::new(ROWS, ListAlignment::Top, px(OVERDRAW));
    let _ = state.clone().with_uniform_item_height(px(26.0));
    let time = |what: &str, run: &dyn Fn()| {
        let rounds = 200;
        let started = std::time::Instant::now();
        for _ in 0..rounds {
            run();
        }
        let micros = started.elapsed().as_secs_f64() * 1e6 / f64::from(rounds);
        println!("{what}: {micros:.1} us");
    };
    time("compare 5000 rows, one changed (as before this)", &|| {
        let prefix = plain.iter().zip(&one).take_while(|(a, b)| a == b).count();
        std::hint::black_box(prefix);
    });
    time("one row changed: its height kept", &|| {
        invalidate_changed(&state, &plain, &one, true);
    });
    time("one row changed: spliced, as a list nobody reads", &|| {
        invalidate_changed(&state, &plain, &one, false);
    });
    time("every row changed: heights kept", &|| {
        invalidate_changed(&state, &plain, &all, true);
    });
    time("every row counted again (a pass over all)", &|| {
        let _ = state.clone().with_uniform_item_height(px(26.0));
    });
    time("every row copied for the list (as before this)", &|| {
        std::hint::black_box(Rc::new(one.to_vec()));
    });
    let kept = std::cell::RefCell::new(Rc::new(plain.clone()));
    time("the changed row copied into the list's rows", &|| {
        Rc::make_mut(&mut kept.borrow_mut()).splice(2500..2501, one[2500..2501].iter().cloned());
    });
}
