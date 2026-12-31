//! Rows that move under a pointer at rest: copied while it stays over the
//! same row and cell, drawn anew when it comes to another.

use super::*;

/// Small steps, some that leave the same row and cell under the pointer.
const STEPS: &[f32] = &[
    0., 2., 4., 6., 8., 10., 12., 14., 16., 18., 20., 60., 62., 64., 62., 60., 2., 0.,
];

fn run(
    cx: &mut TestAppContext,
    scene: Scene,
    scale: f32,
    at: (f32, f32),
    retain: bool,
) -> (Vec<Vec<String>>, HashMap<RetainedDraw, usize>) {
    let opened = open_at(cx, scene, retain, scale);
    let pointer = point(px(at.0), px(at.1));
    opened
        .cx
        .simulate_mouse_move(pointer, None, Modifiers::default());
    draw(opened.cx);
    opened.draws.borrow_mut().clear();
    let mut frames = Vec::new();
    for to in STEPS {
        opened.scroll.set_offset(point(px(0.0), px(-to)));
        draw(opened.cx);
        frames.push(drawn(opened.cx));
    }
    let draws = opened.draws.borrow().clone();
    (frames, draws)
}

#[sumi::test]
fn a_row_is_moved_while_the_pointer_stays_over_the_same_of_it(cx: &mut TestAppContext) {
    // Over a row's own fill, over a cell in it, and at the view's edge.
    for at in [(12.0, 60.0), (80.0, 60.0), (80.0, 12.0), (80.0, 125.0)] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for cells in [0, 3] {
                let (kept, draws) = run(cx, scrolled(30, cells), scale, at, true);
                let (whole, _) = run(cx, scrolled(30, cells), scale, at, false);
                for (index, (kept, whole)) in kept.iter().zip(&whole).enumerate() {
                    assert_same(
                        kept,
                        whole,
                        &format!("{at:?} at {scale}, {cells} cells, frame {index}"),
                    );
                }
                if at.1 == 60.0 && cells == 0 {
                    // Drawn anew on every frame before, one or two at a time.
                    assert!(
                        count(&draws, RetainedDraw::Redrawn) < STEPS.len(),
                        "{at:?} at {scale}: {draws:?}"
                    );
                }
            }
        }
    }
}

#[sumi::test]
fn a_moved_row_hears_the_pointer_come_and_go(cx: &mut TestAppContext) {
    let run = |cx: &mut TestAppContext, retain: bool| {
        let opened = open(cx, scrolled(30, 3), retain);
        let to = |cx: &mut VisualTestContext, x: f32, y: f32| {
            cx.simulate_mouse_move(point(px(x), px(y)), None, Modifiers::default());
            draw(cx);
            drawn(cx)
        };
        let mut frames = vec![to(opened.cx, 80.0, 60.0)];
        for offset in [2.0, 4.0, 6.0] {
            opened.scroll.set_offset(point(px(0.0), px(-offset)));
            draw(opened.cx);
            frames.push(drawn(opened.cx));
        }
        // To the cell beside it, off the rows, and back.
        for (x, y) in [(120.0, 60.0), (290.0, 390.0), (80.0, 60.0)] {
            frames.push(to(opened.cx, x, y));
        }
        frames
    };
    let (kept, whole) = (run(cx, true), run(cx, false));
    for (index, (kept, whole)) in kept.iter().zip(&whole).enumerate() {
        assert_same(kept, whole, &format!("frame {index}"));
    }
}
