//! `textgrid` nodes drawn through the host's own `RootView` on GPUI's test
//! platform: what is painted, and where.

use std::sync::mpsc;

use sumi::{px, size, TestAppContext};

use crate::events::EventSender;
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

/// What the window drew of a grid 10 by 20 cells of `lines`, and the size of
/// the row the grid is in.
fn drawn(cx: &mut TestAppContext, lines: &str) -> (Vec<String>, (f32, f32)) {
    let tree = format!(
        r##"{{"type":"view","props":{{"id":"1"}},"children":[
          {{"type":"view","props":{{"id":"2","direction":"row"}},"children":[
            {{"type":"textgrid","props":{{"id":"3","columns":8,"cellWidth":10,"cellHeight":20,
              "size":14,"color":"#ffffff","lines":{lines}}}}}]}}]}}"##
    );
    let tree = parse_tree(&tree).expect("the grid parses");
    let (tx, _rx) = mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let map = layout.clone();
    let (_view, cx) =
        cx.add_window_view(|_, cx| RootView::new(Document::new(tree), false, events, map, cx));
    cx.simulate_resize(size(px(200.0), px(100.0)));
    cx.run_until_parked();
    let scene = cx.update(|window, cx| {
        let _ = window.draw(cx);
        window.last_scene_drawn()
    });
    let row = layout
        .snapshot()
        .into_iter()
        .find(|node| node.id == "2")
        .expect("the row was laid out");
    (scene, (row.width, row.height))
}

fn quads(scene: &[String]) -> usize {
    scene.iter().filter(|line| line.starts_with("Quad")).count()
}

#[sumi::test]
fn a_grid_is_one_box_as_tall_as_its_lines(cx: &mut TestAppContext) {
    let (scene, (_, height)) = drawn(cx, r#"[[{"x":0,"width":2,"text":"ab"}],[],[]]"#);
    assert_eq!(height, 60.0);
    assert_eq!(quads(&scene), 0, "{scene:#?}");
}

#[sumi::test]
fn a_frame_is_one_quad_an_edge_and_backgrounds_join(cx: &mut TestAppContext) {
    // A run of one line is one quad, however long; so are two spans on one background.
    let (scene, _) = drawn(
        cx,
        r##"[[{"x":0,"width":8,"text":"────────"}],
             [{"x":0,"width":3,"text":"abc","background":"#223344"},
              {"x":3,"width":2,"text":"de","background":"#223344","bold":true}]]"##,
    );
    assert_eq!(quads(&scene), 2, "{scene:#?}");
}

#[sumi::test]
fn every_shape_and_every_underline_paints(cx: &mut TestAppContext) {
    let (scene, _) = drawn(
        cx,
        r#"[[{"x":0,"width":4,"text":"╭╮╯╰"},{"x":4,"width":3,"text":"╱╲╳"}],
            [{"x":0,"width":2,"text":"ab","underline":"curly"},
             {"x":2,"width":1,"text":"c","underline":"double"},
             {"x":3,"width":1,"text":"d","lineThrough":true}]]"#,
    );
    let count = |kind: &str| scene.iter().filter(|line| line.starts_with(kind)).count();
    assert_eq!(count("PaintedPath"), 4);
    assert_eq!(count("Underline"), 1);
    // Four corners, two lines under "c" and one through "d".
    assert!(quads(&scene) >= 7);
}
