//! Rows and cells drawn alone over the last frame (`Window::on_patch_frame`)
//! between scrolls, with a virtual list's rows leaving and coming back:
//! drawings that were moved, copied and set aside are drawn over, and what
//! was drawn over is moved, copied and set aside.

use sumi::PatchFrame;

use super::any_steps::{any_change, change, is_sliver, settle, Any, Change, ROWS};
use super::*;

const STEPS: usize = 80;

fn any_step(any: &mut Any) -> Vec<Change> {
    match any.below(5) {
        0..=2 => vec![Change::Point(any.below(300) as f32, any.below(150) as f32)],
        3 => vec![Change::ScrollBy(any.of(&[1., -2., 4., 13., -13., 40.]))],
        _ => vec![any_change(any)],
    }
}

/// Every frame of `steps`, and how many were drawn over the one before.
fn run(
    cx: &mut TestAppContext,
    cells: usize,
    scale: f32,
    steps: &[Vec<Change>],
    retain: bool,
) -> (Vec<Vec<String>>, usize) {
    let mut scene = scrolled(ROWS, cells);
    scene.patchable = true;
    let mut opened = open_at(cx, scene, retain, scale);
    let over = Rc::new(Cell::new(0));
    if retain {
        let over = over.clone();
        opened.cx.update(|window, _| {
            window.on_patch_frame(move |frame, _, _| {
                if matches!(frame, PatchFrame::Drawn(_)) {
                    over.set(over.get() + 1);
                }
            })
        });
        // The first is drawn over a whole one it was there for.
        draw(opened.cx);
    }
    let mut scrolled = 0.;
    let mut frames = Vec::new();
    for step in steps {
        for to in step {
            change(&mut opened, &mut scrolled, *to);
        }
        // What only the pointer changed is drawn by now.
        if !matches!(step[..], [Change::Point(..)]) {
            draw(opened.cx);
            settle(&mut opened);
        }
        let mut frame = drawn(opened.cx);
        frame.retain(|line| !is_sliver(line));
        frames.push(frame);
    }
    (frames, over.get())
}

/// `MIRIN_ANY_SEED` and `MIRIN_ANY_RUNS` ask for others.
#[sumi::test]
fn rows_drawn_over_the_last_frame_go_on_as_any_do(cx: &mut TestAppContext) {
    let env = |name: &str, or: u64| {
        std::env::var(name).map_or(or, |value| value.parse().expect("a number"))
    };
    let (first, runs) = (env("MIRIN_ANY_SEED", 1), env("MIRIN_ANY_RUNS", 12));
    let mut drawn_over = 0;
    for seed in first..first + runs {
        let mut any = Any(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let scale = any.of(&[1.0, 1.25, 1.5, 2.0, 1.75]);
        let cells = any.of(&[0, 3]);
        let steps: Vec<_> = (0..STEPS).map(|_| any_step(&mut any)).collect();
        let (kept, over) = run(cx, cells, scale, &steps, true);
        let (whole, _) = run(cx, cells, scale, &steps, false);
        drawn_over += over;
        for (index, (kept, whole)) in kept.iter().zip(&whole).enumerate() {
            let last = &steps[index.saturating_sub(5)..=index];
            let what = format!("seed {seed} at {scale}, {cells} cells, step {index}: {last:?}");
            assert_same(kept, whole, &what);
        }
    }
    eprintln!("{drawn_over} of {} steps drawn over", runs as usize * STEPS);
    assert!(drawn_over > runs as usize * STEPS / 5);
}
