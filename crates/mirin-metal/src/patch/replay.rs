//! An opt-in measurement of the same selection changes as the React store benchmark.
//! Run with `cargo test --locked --release --lib patch::replay -- --ignored --nocapture --test-threads=1`.

use std::process::Command;
use std::time::Instant;

use super::{parse_patch, Document, PatchOp};
use crate::tree::parse_tree;

/// Generate the record before timing. Both sides use their normal serializers and parsers.
fn record(rows: usize, workload: &str) -> String {
    let output = Command::new("bun")
        .env("NODE_ENV", "production")
        .arg("../../packages/metal/bench/store/record.tsx")
        .arg(rows.to_string())
        .arg(workload)
        .output()
        .expect("this measurement needs Bun and the installed workspace");
    assert!(
        output.status.success(),
        "renderer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("Bun wrote UTF-8 JSON")
}

// A saved position may point
// at another ID, be outside the new list, or refer to a discarded document after rollback.
#[test]
fn selection_survives_sibling_changes_and_replacement() {
    let tree = parse_tree(
        r#"{"type":"view","props":{"id":"root"},"children":[
        {"type":"view","props":{"id":"a"}},
        {"type":"view","props":{"id":"b"}},
        {"type":"view","props":{"id":"c"}}
    ]}"#,
    )
    .unwrap();
    let mut doc = Document::new(tree.clone());
    let changes = parse_patch(
        r##"{"patch":[
        {"op":"insert","parent":"root","before":"a","node":{"type":"view","props":{"id":"d"}}},
        {"op":"set","id":"b","node":{"type":"view","props":{"id":"b","background":"#222222"}}},
        {"op":"move","id":"c","parent":"d"},
        {"op":"remove","id":"a"},
        {"op":"set","id":"c","node":{"type":"view","props":{"id":"c","background":"#333333"}}},
        {"op":"set","id":"b","node":{"type":"view","props":{"id":"b","background":"#444444"}}}
    ]}"##,
    )
    .unwrap();
    doc.apply(changes).expect("shift, reparent and shorten");
    let expected = parse_tree(
        r##"{"type":"view","props":{"id":"root"},"children":[
        {"type":"view","props":{"id":"d"},"children":[
            {"type":"view","props":{"id":"c","background":"#333333"}}
        ]},
        {"type":"view","props":{"id":"b","background":"#444444"}}
    ]}"##,
    )
    .unwrap();
    assert_eq!(*doc, expected);
    let failed = parse_patch(
        r#"{"patch":[
        {"op":"move","id":"b","parent":"root","before":"d"},
        {"op":"set","id":"c","node":{"type":"view","props":{"id":"c"}}},
        {"op":"remove","id":"absent"}
    ]}"#,
    )
    .unwrap();
    assert!(doc.apply(failed).is_err());
    assert_eq!(*doc, expected);
    doc.replace(tree.clone());
    let set = parse_patch(
        r#"{"patch":[{"op":"set","id":"c","node":{"type":"view","props":{"id":"c"}}}]}"#,
    )
    .unwrap();
    doc.apply(set).expect("replacement has a new index");
    assert_eq!(*doc, tree);
}

fn report(rows: usize, position: &str, stage: &str, mut ns: Vec<u128>) {
    ns.sort_unstable();
    let micros = |percentile: usize| ns[(ns.len() * percentile).div_ceil(100) - 1] as f64 / 1e3;
    eprintln!(
        "{rows:4} rows {position:6} {stage:6} p50 {:7.2} us  p95 {:7.2} us",
        micros(50),
        micros(95)
    );
}

#[test]
#[ignore = "measurement with the installed Bun workspace"]
fn selection_by_sibling_position() {
    for rows in [100, 500, 2500] {
        let wire = record(rows, "position");
        let mut lines = wire.lines();
        let tree = parse_tree(lines.next().expect("initial tree")).expect("valid driver tree");
        let mut document = Document::new(tree.clone());
        for position in ["head", "middle", "tail"] {
            if position != "head" {
                let setup = parse_patch(lines.next().expect("position selection")).unwrap();
                document.apply(setup).expect("move to the next pair");
            }
            let pair = [lines.next().unwrap(), lines.next().unwrap()];
            for line in pair {
                let patch = parse_patch(line).expect("driver patch");
                assert!(matches!(
                    &patch[..],
                    [PatchOp::Set { .. }, PatchOp::Set { .. }]
                ));
            }
            if position == "head" {
                // Only the first patch builds the index. Clone the input outside the timer.
                let mut first = Vec::new();
                for _ in 0..31 {
                    let mut fresh = Document::new(tree.clone());
                    let ops = parse_patch(pair[0]).unwrap();
                    let start = Instant::now();
                    fresh.apply(ops).expect("first selection");
                    first.push(start.elapsed().as_nanos());
                }
                report(rows, position, "first", first);
            }
            let mut parse = Vec::with_capacity(1000);
            let mut apply = Vec::with_capacity(1000);
            // Even counts leave the first row in this pair selected.
            for i in 0..1040 {
                let start = Instant::now();
                let ops = parse_patch(pair[i % 2]).expect("parse selection");
                let parsed = start.elapsed();
                let start = Instant::now();
                document.apply(ops).expect("apply selection");
                let applied = start.elapsed();
                if i >= 40 {
                    parse.push(parsed.as_nanos());
                    apply.push(applied.as_nanos());
                }
            }
            report(rows, position, "parse", parse);
            report(rows, position, "apply", apply);
        }
        assert!(lines.next().is_none());
    }
}

/// The native window updates list state after the document changes. Isolate just that step.
#[test]
#[ignore = "measurement with the installed Bun workspace"]
fn selection_by_row_distance() {
    let rows = 2500;
    let wire = record(rows, "distance");
    let mut lines = wire.lines();
    let tree = parse_tree(lines.next().expect("initial tree")).expect("valid driver tree");
    let mut document = Document::new(tree.clone());
    let mut lists = std::collections::HashMap::new();
    crate::list::sync(&mut lists, &document, None);
    assert_eq!(lists.len(), 1);
    for distance in ["next", "half", "last"] {
        let pair = [lines.next().unwrap(), lines.next().unwrap()];
        let mut sync = Vec::with_capacity(200);
        for i in 0..224 {
            let ops = parse_patch(pair[i % 2]).expect("parse selection");
            assert_eq!(ops.len(), 2);
            let applied = document.apply(ops).expect("apply selection");
            let start = Instant::now();
            crate::list::sync_patch(&mut lists, &document, &applied, None);
            let elapsed = start.elapsed();
            if i >= 24 {
                sync.push(elapsed.as_nanos());
            }
        }
        assert_eq!(*document, tree);
        report(rows, distance, "list", sync);
    }
    assert!(lines.next().is_none());
}
