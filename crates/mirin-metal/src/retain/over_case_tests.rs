//! What `over_mixed_tests.rs` found, each made small.

use serde_json::{json, Value};
use sumi::TestAppContext;

use super::over_field_tests::Act;
use super::over_mixed_tests::{Flaw, Turn, Windows};
use super::over_tests::Step;

fn patch(ops: Value) -> Turn {
    let ops = ops.to_string();
    let ops = ops.trim_start_matches('[').trim_end_matches(']');
    Turn::One(Act::Step(Step::Patch(ops.to_owned())))
}

fn all_agree(page: &Value, scale: f32, turns: &[Turn]) -> usize {
    let mut apps = [(); 3].map(|()| TestAppContext::single());
    let mut windows = Windows::open(&mut apps, &page.to_string(), scale);
    for turn in turns {
        if let Err(Flaw::New(flaw) | Flaw::Old(flaw)) = windows.take(turn) {
            panic!("at {scale}, after {turn:?}: {flaw}");
        }
    }
    windows.drawn_over()
}

/// The field's row had nothing under the card but a border cut to no width.
/// Its new background is under the card too.
#[sumi::test]
fn a_background_a_field_gets_is_under_the_card_over_it(_cx: &mut TestAppContext) {
    let page = json!({"type": "view", "props": {"id": "page"}, "children": [
        {"type": "view", "props": {"id": "clip", "width": 7, "clip": true}, "children": [
            {"type": "view", "props": {"id": "row", "direction": "row", "gap": 6}, "children": [
                {"type": "text", "props": {"id": "words"}, "children": ["words"]},
                {"type": "input", "props": {"id": "field", "borderColor": "#3f3f46"}},
            ]},
        ]},
        {"type": "view", "props": {"id": "card", "absolute": true, "padding": 3,
            "background": "#18181b"}, "children": []},
    ]});
    let set = json!([{"op": "set", "id": "row", "node": {"type": "view",
        "props": {"id": "row", "direction": "row", "gap": 6, "background": "#1e3a8a"}}}]);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        all_agree(&page, scale, &[patch(set.clone())]);
    }
}
