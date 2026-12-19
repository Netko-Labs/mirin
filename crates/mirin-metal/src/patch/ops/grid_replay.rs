//! Exercise the grid patch path with real font shaping and a headless atlas.
//! No display, compositor, display clock, Bun runtime or terminal is involved.

use std::fmt::Write;
use std::sync::{mpsc, Arc};
use std::time::Instant;

use sumi::{px, size, TestAppContext, TestDispatcher};

use crate::events::EventSender;
use crate::patch::{parse_patch, Document};
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

const ROWS: usize = 43;
const WARMUP: usize = 64;
const SAMPLES: usize = 10 * WARMUP;
const COLORS: [&str; 6] = ["b5bd68", "f0c674", "81a2be", "b294bb", "8abeb7", "cc6666"];

// Match the driver's numeric IDs and field order. Colour changes, a one-cell border,
// ASCII, a space and a two-cell ideograph recur every eight cells.
fn row(y: usize, tick: usize) -> String {
    let mut spans = String::new();
    for i in 0..21 {
        let x = i * 8;
        let number = (tick * 71 + y * 17 + i) & 0xffff;
        let color = COLORS[(y + i) % COLORS.len()];
        write!(
            spans,
            r##"{{"x":{x},"width":6,"text":"│{number:04x} ","color":"#{color}"}},{{"x":{},"width":2,"text":"界","color":"#{color}"}},"##,
            x + 6
        )
        .unwrap();
    }
    format!(
        r##"{{"type":"textgrid","props":{{"id":"{y}","columns":172,"cellWidth":8,"cellHeight":18,"lines":[[{spans}{{"x":168,"width":4,"text":"    "}}]],"size":13,"color":"#e4e8f7"}}}}"##
    )
}

fn mount() -> String {
    let rows = (0..ROWS)
        .map(|y| format!(r#"{{"type":"view","props":{{"id":"w{y}","height":18,"shrink":false}},"children":[{}]}}"#, row(y, 0)))
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"type":"view","props":{{"id":"root","fill":true}},"children":[{rows}]}}"#)
}

fn update(tick: usize) -> String {
    let sets = (0..ROWS)
        .map(|y| format!(r#"{{"op":"set","id":"{y}","node":{}}}"#, row(y, tick)))
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"patch":[{sets}]}}"#)
}

// Changing an ID or adding an escaped string can silently switch the replay
// to the general decoder. Keep both levels of the driver format under test.
#[test]
fn replay_uses_the_driver_grid_decoders() {
    let wire = update(1);
    let ops = super::grid_sets(&wire).expect("numeric grid sets");
    assert_eq!(ops.len(), ROWS);
    assert_eq!(ops, super::general(&wire).unwrap());
    for y in 0..ROWS {
        let node = row(y, 1);
        let (_, props) = node.split_once(r#""props":"#).unwrap();
        let (_, rest) = super::grid::row(props, 0).expect("single-line grid");
        assert_eq!(rest, "}");
    }
}

fn report(label: &str, mut samples: Vec<u128>) {
    samples.sort_unstable();
    let n = samples.len();
    eprintln!(
        "{label}   median {:.1} us, p95 {:.1} us ({n} frames)",
        (samples[(n - 1) / 2] + samples[n / 2]) as f64 / 2_000.0,
        samples[(n * 95).div_ceil(100) - 1] as f64 / 1_000.0
    );
}

#[test]
#[ignore = "opt-in measurement of full-screen grid updates in release mode"]
fn grid_frame_time() {
    #[cfg(target_os = "macos")]
    let text = sumi_apple::AppleTextSystem::new();
    #[cfg(target_os = "linux")]
    let text = sumi_wgpu::CosmicTextSystem::new("DejaVu Sans");
    let mut cx =
        TestAppContext::build_with_text_system(TestDispatcher::new(0), None, Arc::new(text));
    let tree = parse_tree(&mount()).expect("grid tree");
    let updates: Vec<String> = (1..=WARMUP).map(update).collect();
    let (tx, _rx) = mpsc::channel();
    let map = LayoutMap::default();
    let events = EventSender::new(tx, map.clone());
    let (view, window) =
        cx.add_window_view(move |_, cx| RootView::new(Document::new(tree), false, events, map, cx));
    window.simulate_resize(size(px(1410.), px(808.)));
    window.simulate_scale_factor_change(2.);
    window.run_until_parked();
    let mut decode = Vec::with_capacity(SAMPLES);
    let mut apply = Vec::with_capacity(SAMPLES);
    let mut draw = Vec::with_capacity(SAMPLES);
    let mut frame = Vec::with_capacity(SAMPLES);
    for (index, wire) in updates.iter().cycle().take(WARMUP + SAMPLES).enumerate() {
        let start = Instant::now();
        let ops = parse_patch(wire).expect("grid patch");
        let parsed = Instant::now();
        let applied = window.update(|window, cx| {
            view.update(cx, |view, cx| view.apply_patch(ops, cx))
                .expect("apply grid update");
            let applied = Instant::now();
            window.refresh();
            window.draw(cx).clear(cx);
            applied
        });
        let end = Instant::now();
        if index >= WARMUP {
            decode.push((parsed - start).as_nanos());
            apply.push((applied - parsed).as_nanos());
            draw.push((end - applied).as_nanos());
            frame.push((end - start).as_nanos());
        }
    }
    let count = window.update(|window, _| {
        window
            .last_scene_drawn()
            .iter()
            .filter(|p| p.contains("MonochromeSprite"))
            .count()
    });
    assert!(
        count >= ROWS * 21 * 4,
        "only {count} glyphs in the last frame"
    );
    report("decode", decode);
    report("apply", apply);
    report("draw", draw);
    report("full frame", frame);
}
