//! What a subtree drawn over the last frame, or given up, leaves behind.

use sumi::TestAppContext;

use super::over;
use super::over_tests::{assert_same, name, row_props, Page, Step};
use crate::patch::parse_patch;

/// A card redrawn inside a row that is drawn over (the pointer moved on it
/// since) still has its nodes once a whole frame copies the row.
#[sumi::test]
fn what_is_redrawn_inside_a_spot_stays_laid_out(cx: &mut TestAppContext) {
    let mut other = cx.clone();
    let mut pages = [
        Page::open(cx, 1.0, false),
        Page::open(&mut other, 1.0, true),
    ];
    let row = |color| {
        format!(
            r#"{{"op":"set","id":"row0","node":{{"type":"view",{}}}}}"#,
            row_props(0, color)
        )
    };
    let longer = format!(
        r#"{{"op":"set","id":"name29","node":{}}}"#,
        name(29, "a much longer name", "#e4e4e7")
    );
    let mut drawn = Vec::new();
    for page in &mut pages {
        for by in [0.0, 3.0] {
            let at = page.on("card1", by);
            page.step(&Step::Move(at));
        }
        over::take_drawn_over();
        page.patch(&row("#1e3a8a"));
        assert_eq!(over::take_drawn_over(), usize::from(!page.whole));
        page.patch(&longer);
        drawn.push(page.drawn());
    }
    assert_same(&drawn[0].2, &drawn[1].2, "laid out");
    assert_same(&drawn[0].0, &drawn[1].0, "drawn");
}

/// A pressed card and the row around it are notified at once (the pointer
/// went to a card the row itself draws): neither is drawn over, and the card
/// is still pressed.
#[sumi::test]
fn a_press_outlives_a_spot_given_up(cx: &mut TestAppContext) {
    let mut other = cx.clone();
    let mut pages = [
        Page::open(cx, 1.0, false),
        Page::open(&mut other, 1.0, true),
    ];
    // In each row: which of the two is found first differs.
    for (kept, of_the_row) in [(0, 3), (6, 11), (12, 15), (18, 23), (24, 27)] {
        let drawn = pages.each_mut().map(|page| {
            let kept = page.on(&format!("card{kept}"), 0.0);
            let of_the_row = page.on(&format!("card{of_the_row}"), 0.0);
            page.step(&Step::Move(kept));
            page.step(&Step::Down(kept));
            over::take_drawn_over();
            page.step(&Step::Move(of_the_row));
            assert_eq!(over::take_drawn_over(), 0);
            let drawn = page.drawn();
            page.step(&Step::Up(of_the_row));
            drawn
        });
        assert_same(&drawn[0].0, &drawn[1].0, &format!("card{kept}: drawn"));
    }
}

/// Patches to a window that is not drawn (hidden) leave one note of each
/// node, however many come.
#[sumi::test]
fn a_window_not_drawn_notes_a_node_once(cx: &mut TestAppContext) {
    let page = Page::open(cx, 1.0, false);
    let view = page.view.clone();
    page.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            for turn in 0..50 {
                let color = ["#1e3a8a", "#7f1d1d"][turn % 2];
                let set = format!(
                    r#"{{"patch":[{{"op":"set","id":"row0","node":{{"type":"view",{}}}}}]}}"#,
                    row_props(0, color)
                );
                let ops = parse_patch(&set).expect("well-formed patch");
                let held = view.apply_patch(ops, cx).expect("the patch applies");
                view.notify_changed(held, window, cx);
            }
            assert_eq!(view.over.rows.len(), 1);
        })
    });
}
