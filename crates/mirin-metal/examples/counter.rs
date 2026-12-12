//! A Rust driver thread plays the same role as the Bun/React reconciler.
//! It owns the count and sends a new UI tree on each press.
//! Run from this crate's directory: `cargo run --example counter`

use std::sync::mpsc;

use mirin_metal::{parse_tree, DriverMessage, EventKind, NativeUiEvent, NativeUiOptions, NodeSpec};

fn tree(count: u32) -> NodeSpec {
    let json = format!(
        r##"{{
          "type": "view",
          "props": {{"fill": true, "center": true, "gap": 12, "background": "#111114"}},
          "children": [
            {{"type": "text", "props": {{"size": 28, "color": "#f4f4f5"}},
              "children": ["count: {count}"]}},
            {{"type": "view",
              "props": {{"id": "increment", "onPress": true, "padding": 12,
                         "cornerRadius": 8, "background": "#3b82f6", "center": true}},
              "children": [
                {{"type": "text", "props": {{"color": "#ffffff"}}, "children": ["tap me"]}}
              ]}}
          ]
        }}"##
    );
    parse_tree(&json).expect("driver-authored tree is statically valid JSON")
}

fn main() {
    let (update_tx, update_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel::<NativeUiEvent>();

    // Queue the first frame before run waits for driver updates.
    let initial = tree(0);
    update_tx
        .send(DriverMessage::Tree(Box::new(initial.clone())))
        .expect("the receiver is still here");

    std::thread::spawn(move || {
        let mut count = 0u32;
        while let Ok(event) = event_rx.recv() {
            if event.node_id == "increment" && matches!(event.kind, EventKind::Press(_)) {
                count += 1;
                if update_tx
                    .send(DriverMessage::Tree(Box::new(tree(count))))
                    .is_err()
                {
                    return;
                }
            }
        }
    });

    mirin_metal::run(
        NativeUiOptions {
            title: "mirin metal counter (alpha)".into(),
            ..Default::default()
        },
        initial,
        update_rx,
        event_tx,
    );
}
