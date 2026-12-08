//! Images the host can and cannot draw, on GPUI's test platform: which
//! files draw, and what a driver that listens (`onError`) hears of the rest.

use std::sync::mpsc::{channel, Receiver};

use sumi::{px, size, Entity, TestAppContext, VisualTestContext};

use crate::events::{EventKind, EventSender, NativeUiEvent};
use crate::patch::{parse_patch, Document};
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

/// A file of `tests/images`.
fn file(name: &str) -> String {
    format!("{}/tests/images/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A window of images, each `(id, file, listens)`.
fn page(images: &[(&str, String, bool)]) -> String {
    let nodes: Vec<String> = images
        .iter()
        .map(|(id, src, listens)| {
            let on_error = if *listens { r#","onError":true"# } else { "" };
            format!(
                r#"{{"type":"image","props":{{"id":"{id}","src":{src:?},"width":64,"height":48{on_error}}}}}"#
            )
        })
        .collect();
    format!(
        r#"{{"type":"view","props":{{"id":"root","fill":true}},"children":[{}]}}"#,
        nodes.join(",")
    )
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    json: &str,
) -> (
    Entity<RootView>,
    Receiver<NativeUiEvent>,
    &'a mut VisualTestContext,
) {
    let tree = parse_tree(json).expect("test tree must parse");
    let (tx, events) = channel();
    let layout = LayoutMap::default();
    let sender = EventSender::new(tx, layout.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, sender, layout, cx)
    });
    cx.simulate_resize(size(px(400.0), px(300.0)));
    settle(cx);
    (view, events, cx)
}

/// Frames until every file has been read and decoded, or given up on.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
}

/// The `imageerror` events since last asked: each node and why.
fn errors(events: &Receiver<NativeUiEvent>) -> Vec<(String, String)> {
    let mut errors: Vec<(String, String)> = events
        .try_iter()
        .filter_map(|event| match event.kind {
            EventKind::ImageError { reason } => Some((event.node_id, reason)),
            _ => None,
        })
        .collect();
    errors.sort();
    errors
}

fn told(id: &str, reason: &str) -> (String, String) {
    (id.to_owned(), reason.to_owned())
}

#[sumi::test]
fn an_image_that_cannot_be_drawn_tells_a_driver_that_listens(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_view, events, _cx) = open(
        cx,
        &page(&[
            ("png", file("ok.png"), true),
            ("webp", file("ok.webp"), true),
            ("svg", file("ok.svg"), true),
            ("avif", file("ok.avif"), true),
            ("words", file("words.png"), true),
            ("gone", file("nothing-here.png"), true),
            ("folder", file(""), true),
            ("quiet", file("words.png"), false),
        ]),
    );
    // PNG, WebP and an SVG document draw. AVIF has no decoder, and a file
    // that is not a picture, not there, or not a file is told as such; one
    // whose driver does not listen is drawn as nothing, in silence.
    assert_eq!(
        errors(&events),
        [
            told("avif", "not an image the host can decode"),
            told("folder", "not a file"),
            told("gone", "no such file"),
            told("words", "not an image the host can decode"),
        ]
    );
}

#[sumi::test]
fn a_failure_is_told_once_for_each_file(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (view, events, cx) = open(cx, &page(&[("picture", file("words.png"), true)]));
    assert_eq!(errors(&events).len(), 1);
    // Drawn again and again, it says no more.
    settle(cx);
    assert!(errors(&events).is_empty());
    // Another file that fails is news, one that draws is not, and the one
    // that failed, shown again after it, is told again.
    for (src, wanted) in [
        (file("ok.avif"), 1),
        (file("ok.png"), 0),
        (file("ok.avif"), 1),
    ] {
        let tree = parse_tree(&page(&[("picture", src, true)])).expect("tree");
        cx.update(|_, cx| view.update(cx, |view, cx| view.set_tree(tree, cx)));
        settle(cx);
        assert_eq!(errors(&events).len(), wanted);
    }
}

/// The pictures the last frame drew, each as the frame describes it.
fn pictures(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| {
        window
            .last_scene_drawn()
            .into_iter()
            .filter(|line| line.starts_with("PolychromeSprite"))
            .collect()
    })
}

#[sumi::test]
fn an_image_keeps_its_picture_while_its_new_file_loads(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (view, _events, cx) = open(cx, &page(&[("picture", file("ok.png"), false)]));
    let before = pictures(cx);
    assert_eq!(before.len(), 1, "the first file is drawn");
    // The file changes (a Dock icon magnified, lit, or in the other mode):
    // the frame drawn before the new file is read and decoded still shows
    // the old picture where it was, never nothing.
    let tree = parse_tree(&page(&[("picture", file("ok.svg"), false)])).expect("tree");
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_tree(tree, cx)));
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert_eq!(pictures(cx), before, "the old picture stands in");
    // Once it is in, the new picture (the SVG, drawn at twice its size).
    settle(cx);
    let after = pictures(cx);
    assert_eq!(after.len(), 1, "the new file is drawn");
    assert_ne!(after, before, "the new picture, not the old one");
}

/// Three keys as the Dock draws them, in short: retained subtrees (a key, its
/// picture's box) around each image, the third's file `third`.
fn keys(third: &str) -> String {
    let key = |index: usize, src: &str| {
        format!(
            r#"{{"type":"view","props":{{"id":"key{index}"}},"children":[
              {{"type":"view","props":{{"id":"box{index}"}},"children":[
                {{"type":"image","props":{{"id":"picture{index}","src":{src:?},"width":64,"height":48}}}},
                {{"type":"view","props":{{"id":"lamp{index}","width":4,"height":4}}}},
                {{"type":"view","props":{{"id":"mark{index}","width":4,"height":4}}}}]}},
              {{"type":"view","props":{{"id":"dot{index}","width":4,"height":4}}}}]}}"#
        )
    };
    format!(
        r#"{{"type":"view","props":{{"id":"root","fill":true}},"children":[
          {{"type":"view","props":{{"id":"row"}},"children":[{},{},{}]}}]}}"#,
        key(0, &file("ok.png")),
        key(1, &file("ok.png")),
        key(2, third)
    )
}

/// A frame as the host draws one when the window asks for it: nothing refreshed.
fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[sumi::test]
fn a_kept_subtree_draws_its_new_picture_once_the_file_is_in(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (view, _events, cx) = open(cx, &keys(&file("ok.png")));
    assert_eq!(pictures(cx).len(), 3, "every key's picture is drawn");
    // One key's file changes by a patch, as a driver sends it (the Trash in
    // the other mode), and the host draws a frame for the patch.
    let patch = format!(
        r#"{{"patch":[{{"op":"set","id":"picture2","node":{{"type":"image","props":{{"id":"picture2","src":{:?},"width":64,"height":48}}}}}}]}}"#,
        file("ok.svg")
    );
    let ops = parse_patch(&patch).expect("the patch parses");
    cx.update(|_, cx| view.update(cx, |view, cx| view.apply_patch(ops, cx)))
        .expect("the patch applies");
    frame(cx);
    // The file is read and decoded meanwhile; what that tells the window is
    // all there is to draw the next frame from.
    cx.run_until_parked();
    frame(cx);
    let drawn = pictures(cx);
    assert_eq!(drawn.len(), 3, "every key's picture is drawn: {drawn:#?}");
    assert!(
        drawn
            .iter()
            .any(|line| line.contains("128 px (device) × 96 px (device)")),
        "the new picture (the SVG, at twice its size) is drawn: {drawn:#?}"
    );
}

#[sumi::test]
fn a_new_key_whose_picture_loads_late_is_drawn_once_it_is_in(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (view, _events, cx) = open(cx, &keys(&file("ok.png")));
    // A key comes (an app opened): its picture has nothing to stand in for
    // it, so the frame drawn for the patch draws nothing of it.
    let key = keys(&file("ok.svg"));
    let inserted = key
        .split(r#"{"type":"view","props":{"id":"key2"}"#)
        .nth(1)
        .and_then(|rest| rest.rsplit_once("]}]}"))
        .map(|(body, _)| {
            format!(
                r#"{{"type":"view","props":{{"id":"key3"}}{}"#,
                body.replace("2\"", "3\"")
            )
        })
        .expect("the third key's markup");
    let patch = format!(r#"{{"patch":[{{"op":"insert","parent":"row","node":{inserted}}}]}}"#);
    let ops = parse_patch(&patch).expect("the patch parses");
    cx.update(|_, cx| view.update(cx, |view, cx| view.apply_patch(ops, cx)))
        .expect("the patch applies");
    frame(cx);
    assert_eq!(
        pictures(cx).len(),
        3,
        "the new key's file is still being read"
    );
    // Another frame before the file is in (another key changed).
    let patch = r#"{"patch":[{"op":"set","id":"lamp0","node":{"type":"view","props":{"id":"lamp0","width":5,"height":4}}}]}"#;
    let ops = parse_patch(patch).expect("the patch parses");
    cx.update(|_, cx| view.update(cx, |view, cx| view.apply_patch(ops, cx)))
        .expect("the patch applies");
    frame(cx);
    // The file is in: what that tells the window draws it.
    cx.run_until_parked();
    frame(cx);
    assert_eq!(pictures(cx).len(), 4, "the new key's picture is drawn");
}
