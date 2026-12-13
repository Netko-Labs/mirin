//! Dispatch the same external-selection events as AppKit, OLE and Linux
//! through a painted window. No files or operating-system drags are needed.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use sumi::{
    point, px, size, ExternalPaths, FileDropEvent, MouseButton, TestAppContext, VisualTestContext,
};

use super::{icon_size, DropPhase, RootView};
use crate::events::{EventKind, EventSender, NativeUiEvent};
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;

fn paths() -> [String; 2] {
    let base = if cfg!(windows) { "C:/temp" } else { "/tmp" };
    [format!("{base}/one space.txt"), format!("{base}/二.png")]
}

fn open(cx: &mut TestAppContext) -> (Receiver<NativeUiEvent>, &mut VisualTestContext) {
    let files = serde_json::json!({ "paths": paths() });
    let json = serde_json::json!({
        "type": "view", "props": { "id": "outer", "fill": true, "onDrop": true, "dragFiles": files },
        "children": [{
            "type": "view",
            "props": { "id": "clip", "width": 100, "height": 100, "clip": true },
            "children": [{
                "type": "view",
                "props": { "id": "inner", "width": 180, "height": 100, "onDrop": true, "dragFiles": files }
            }]
        }]
    });
    let tree = parse_tree(&json.to_string()).expect("drag and drop tree");
    let (tx, events) = channel();
    let layout = LayoutMap::default();
    let sender = EventSender::new(tx, layout.clone());
    let (_, cx) = cx.add_window_view(move |_, cx| {
        RootView::new(Document::new(tree), false, sender, layout, cx)
    });
    cx.simulate_resize(size(px(400.0), px(300.0)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    (events, cx)
}

fn enter(cx: &mut VisualTestContext, paths: [String; 2]) {
    cx.simulate_event(FileDropEvent::Entered {
        position: point(px(10.0), px(20.0)),
        paths: ExternalPaths(paths.into_iter().map(PathBuf::from).collect()),
    });
}

fn drops(events: &Receiver<NativeUiEvent>) -> Vec<(String, DropPhase, Vec<String>)> {
    events
        .try_iter()
        .filter_map(|event| match event.kind {
            EventKind::Drop(drop) => Some((event.node_id, drop.phase, drop.paths)),
            _ => None,
        })
        .collect()
}

#[sumi::test]
fn native_selection_tracks_the_deepest_visible_target_and_preserves_order(cx: &mut TestAppContext) {
    let (events, cx) = open(cx);
    enter(cx, paths());
    cx.simulate_event(FileDropEvent::Pending {
        position: point(px(20.0), px(25.0)),
    });
    let position = point(px(120.0), px(25.0));
    cx.simulate_event(FileDropEvent::Pending { position });
    cx.simulate_event(FileDropEvent::Submit { position });
    cx.simulate_event(FileDropEvent::Exited);
    assert_eq!(
        drops(&events),
        [
            ("inner".into(), DropPhase::Enter, paths().to_vec()),
            ("inner".into(), DropPhase::Over, paths().to_vec()),
            ("inner".into(), DropPhase::Leave, vec![]),
            ("outer".into(), DropPhase::Enter, paths().to_vec()),
            ("outer".into(), DropPhase::Drop, paths().to_vec()),
        ]
    );
}

#[sumi::test]
fn cancelled_drop_leaves_once_and_malformed_selections_never_arrive(cx: &mut TestAppContext) {
    let (events, cx) = open(cx);
    enter(cx, paths());
    cx.simulate_event(FileDropEvent::Exited);
    cx.simulate_event(FileDropEvent::Exited);
    assert_eq!(
        drops(&events),
        [
            ("inner".into(), DropPhase::Enter, paths().to_vec()),
            ("inner".into(), DropPhase::Leave, vec![]),
        ]
    );
    let mut invalid = paths();
    invalid[1] = "relative".into();
    enter(cx, invalid);
    cx.simulate_event(FileDropEvent::Submit {
        position: point(px(10.0), px(20.0)),
    });
    assert!(drops(&events).is_empty());
}

#[sumi::test]
fn unsupported_drag_reports_one_cancellation_only_after_a_held_move(cx: &mut TestAppContext) {
    let (events, cx) = open(cx);
    let press = point(px(10.0), px(20.0));
    cx.simulate_mouse_down(press, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(
        point(px(14.0), px(20.0)),
        MouseButton::Left,
        Default::default(),
    );
    cx.simulate_mouse_up(press, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(
        point(px(20.0), px(20.0)),
        MouseButton::Left,
        Default::default(),
    );
    assert!(events
        .try_iter()
        .all(|event| !matches!(event.kind, EventKind::DragEnd { .. })));
    cx.simulate_mouse_down(press, MouseButton::Left, Default::default());
    for x in [16.0, 22.0] {
        cx.simulate_mouse_move(
            point(px(x), px(20.0)),
            MouseButton::Left,
            Default::default(),
        );
    }
    let ended: Vec<_> = events
        .try_iter()
        .filter_map(|event| match event.kind {
            EventKind::DragEnd { dropped } => Some((event.node_id, dropped)),
            _ => None,
        })
        .collect();
    assert_eq!(ended, [("inner".into(), false)]);
}

#[test]
fn preview_size_is_bounded_before_native_scaling() {
    assert_eq!(icon_size(None), 48);
    assert_eq!(icon_size(Some(0)), 1);
    assert_eq!(icon_size(Some(u32::MAX)), 512);
}
