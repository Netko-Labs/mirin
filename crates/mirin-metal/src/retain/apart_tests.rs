//! Kept subtrees built again apart from the tree (`TaffyLayoutEngine::
//! place_detached` in `forks/sumi`) show what a window opened with the tree
//! as it ends shows.

use sumi::TestAppContext;

use super::churn_tests::{open, shown};
use crate::patch::{parse_patch, Document};
use crate::tree::parse_tree;

const FAR: (f32, f32) = (390.0, 290.0);

/// `tree`, shown, then changed by each of `patches` with a frame after each.
fn assert_as_opened(cx: &mut TestAppContext, tree: &str, patches: &[&str]) {
    for scale in [1.0, 1.25, 2.0] {
        let tree = parse_tree(tree).expect("the tree parses");
        let mut now = Document::new(tree.clone());
        let (view, window) = open(cx, tree, scale);
        let mut kept = shown(&view, window, FAR);
        for patch in patches {
            let ops = || parse_patch(patch).expect("the patch parses");
            now.apply(ops()).expect("the patch applies");
            window.update(|_, cx| {
                view.update(cx, |view, cx| {
                    view.apply_patch(ops(), cx).expect("the patch applies")
                })
            });
            kept = shown(&view, window, FAR);
        }
        let (view, window) = open(cx, (**now.tree()).clone(), scale);
        assert!(kept == shown(&view, window, FAR), "at {scale}: {kept:#?}");
    }
}

/// Squeezed by its parent to less than its border takes, a box has the size
/// the tree gives it (none) where its copy, laid out alone, would be as tall
/// as its border and draw it.
#[sumi::test]
fn a_box_with_no_room_for_its_border_does_not_draw_it(cx: &mut TestAppContext) {
    let tree = r##"{"type":"view","props":{"id":"root","fill":true},"children":[
        {"type":"view","props":{"id":"around"},"children":[
          {"type":"view","props":{"id":"box","grow":1,"borderTop":2,"borderColor":"#505050"},"children":[
            {"type":"text","props":{"id":"a"},"children":["a"]},
            {"type":"text","props":{"id":"b"},"children":["b"]},
            {"type":"text","props":{"id":"c"},"children":["a longer text that wraps"]}]},
          {"type":"view","props":{"id":"below"},"children":[
            {"type":"text","props":{"id":"d"},"children":["d"]}]}]}]}"##;
    let squeezed = r#"{"patch":[{"op":"set","id":"around","node":
        {"type":"view","props":{"id":"around","height":9.5}}}]}"#;
    assert_as_opened(cx, tree, &[squeezed]);
}

/// Opacity is set around drawing, not around layout: a subtree drawn again
/// under one finds the subtrees inside it as they were laid out.
#[sumi::test]
fn what_is_drawn_again_under_an_opacity_is_built_onto_its_nodes(cx: &mut TestAppContext) {
    let dot = |id: &str| {
        format!(r##"{{"type":"view","props":{{"id":"{id}","height":9,"background":"#22c55e"}}}}"##)
    };
    let tree = format!(
        r#"{{"type":"view","props":{{"id":"root"}},"children":[
        {{"type":"view","props":{{"id":"faded","opacity":0.5,"padding":4}},"children":[
          {{"type":"view","props":{{"id":"row","padding":4}},"children":[
            {{"type":"view","props":{{"id":"card","padding":4}},"children":[{},{},{}]}}]}}]}}]}}"#,
        dot("a"),
        dot("b"),
        dot("c"),
    );
    let (view, window) = open(cx, parse_tree(&tree).expect("the tree parses"), 1.0);
    shown(&view, window, FAR);
    let taller = r##"{"patch":[{"op":"set","id":"a","node":{"type":"view","props":
        {"id":"a","height":12,"background":"#22c55e"}}}]}"##;
    window.update(|_, cx| {
        view.update(cx, |view, cx| {
            let ops = parse_patch(taller).expect("the patch parses");
            view.apply_patch(ops, cx).expect("the patch applies");
        })
    });
    let away = shown(&view, window, FAR);
    sumi::take_built_apart();
    // Over a drawing, the pointer has it drawn again.
    assert!(away == shown(&view, window, (20.0, 20.0)));
    assert_eq!(sumi::take_built_apart(), 0);
}
