//! Any run of changes draws, frame by frame, what drawing everything does:
//! scrolls, a virtual list's rows leaving and coming back, a pointer that
//! rests or moves, resizes, notices, and changes to the rows.

use super::*;

/// A small xorshift: the same steps for the same seed.
pub(super) struct Any(pub(super) u64);

impl Any {
    pub(super) fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % end
    }

    pub(super) fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Change {
    Nothing,
    ScrollBy(f32),
    ScrollTo(f32),
    Render(usize, usize),
    Point(f32, f32),
    Resize(f32),
    Grow(usize, f32),
    Recolor(usize),
    Above(f32),
    Text(Option<(f32, f32)>),
    Notify(usize),
    /// Every cell is notified, wherever its row is.
    Retint(u32),
    Opacity(f32),
    Cover(f32),
}

pub(super) const ROWS: usize = 30;

pub(super) fn any_change(any: &mut Any) -> Change {
    match any.below(26) {
        0 => Change::Nothing,
        1..=8 => Change::ScrollBy(any.of(&[1., -1., 2., -2., 4., -7., 13., -13., 0.3, 40.])),
        9 => Change::ScrollTo(any.below(400) as f32),
        10..=13 => {
            let first = any.below(ROWS - 8);
            Change::Render(first, first + 4 + any.below(8))
        }
        14 | 15 => Change::Point(any.below(300) as f32, any.below(150) as f32),
        16 => Change::Resize(any.of(&[300., 260., 340.5, 301.])),
        17 => Change::Grow(any.below(ROWS), any.of(&[20., 24., 41., 9., 23.7])),
        18 => Change::Recolor(any.below(ROWS)),
        19 => Change::Above(any.of(&[7., 31., 2., 7.4])),
        20 => Change::Text(any.of(&[None, Some((9., 12.)), Some((10., 15.5))])),
        21 => Change::Notify(any.below(ROWS)),
        22 => Change::Retint(any.below(0x40) as u32 * 0x100),
        23 => Change::Opacity(any.of(&[1., 0.5, 0.])),
        _ => Change::Cover(any.of(&[0., 0., 60., 200.])),
    }
}

pub(super) fn change(opened: &mut Opened, scrolled: &mut f32, change: Change) {
    match change {
        Change::Nothing => {}
        Change::ScrollBy(by) => *scrolled = (*scrolled + by).max(0.),
        Change::ScrollTo(to) => *scrolled = to,
        Change::Render(first, end) => opened.scene.borrow_mut().rendered = first..end,
        Change::Point(x, y) => {
            opened
                .cx
                .simulate_mouse_move(point(px(x), px(y)), None, Modifiers::default())
        }
        Change::Resize(width) => {
            opened.scene.borrow_mut().width = width;
            opened.cx.simulate_resize(size(px(width), px(400.0)));
            opened.cx.run_until_parked();
        }
        Change::Grow(row, height) => {
            let row = &mut opened.scene.borrow_mut().rows[row];
            row.height = height;
            row.version += 1;
        }
        Change::Recolor(row) => {
            let row = &mut opened.scene.borrow_mut().rows[row];
            row.color ^= 0x00ff00;
            row.version += 1;
        }
        Change::Above(above) => opened.scene.borrow_mut().above = above,
        Change::Text(text) => opened.scene.borrow_mut().text = text,
        Change::Notify(row) => {
            let marker = opened.markers[row].entity_id();
            opened.cx.update(|_, cx| cx.notify(marker));
        }
        Change::Retint(tint) => {
            opened.scene.borrow().tint.set(tint);
            let markers = opened.cell_markers.clone();
            opened.cx.update(|_, cx| {
                for marker in &markers {
                    cx.notify(marker.entity_id());
                }
            });
        }
        Change::Opacity(opacity) => opened.scene.borrow_mut().opacity = opacity,
        Change::Cover(cover) => opened.scene.borrow_mut().cover = cover,
    }
    opened
        .scroll
        .set_offset(point(px(0.0), px(-scrolled.floor())));
}

/// A hitbox at a mask's edge, a float step of it inside: which of the two
/// ways of adding up its place leaves one is no difference.
pub(super) fn is_sliver(line: &str) -> bool {
    let numbers = line.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-');
    let numbers: Vec<f32> = numbers.filter_map(|number| number.parse().ok()).collect();
    let [x, y, width, height, left, top, across, down] = numbers[..] else {
        return false;
    };
    let shown_across = (x + width).min(left + across) - x.max(left);
    let shown_down = (y + height).min(top + down) - y.max(top);
    line.starts_with("Hitbox") && shown_across.min(shown_down) < 0.001
}

pub(super) fn settle(opened: &mut Opened) {
    while opened
        .cx
        .update(|window, cx| window.simulate_next_frame(cx))
        > 0
    {
        opened.cx.run_until_parked();
        draw(opened.cx);
    }
}

fn run(
    cx: &mut TestAppContext,
    cells: usize,
    bare: bool,
    scale: f32,
    changes: &[Vec<Change>],
    retain: bool,
) -> Vec<Vec<String>> {
    let mut scene = scrolled(ROWS, cells);
    scene.bare = bare;
    let mut opened = open_at(cx, scene, retain, scale);
    let mut scrolled = 0.;
    let mut frames = Vec::new();
    for to in changes {
        for to in to {
            change(&mut opened, &mut scrolled, *to);
        }
        draw(opened.cx);
        // What came over a drawing that was copied is heard of a frame late,
        // and by what is inside it a frame after that.
        settle(&mut opened);
        let mut frame = drawn(opened.cx);
        frame.retain(|line| !is_sliver(line));
        frames.push(frame);
    }
    frames
}

fn same(cx: &mut TestAppContext, cells: usize, scale: f32, steps: &[Vec<Change>]) {
    let kept = run(cx, cells, false, scale, steps, true);
    let whole = run(cx, cells, false, scale, steps, false);
    for (index, (kept, whole)) in kept.iter().zip(&whole).enumerate() {
        assert_same(kept, whole, &format!("step {index}, {cells} cells"));
    }
}

/// `MIRIN_ANY_SEED` and `MIRIN_ANY_RUNS` ask for others.
#[sumi::test]
fn any_run_of_changes_draws_what_drawing_everything_does(cx: &mut TestAppContext) {
    let env = |name: &str, or: u64| {
        std::env::var(name).map_or(or, |value| value.parse().expect("a number"))
    };
    let (first, runs) = (env("MIRIN_ANY_SEED", 1), env("MIRIN_ANY_RUNS", 12));
    for seed in first..first + runs {
        let mut any = Any(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let scale = any.of(&[1.0, 1.25, 1.5, 2.0, 1.75]);
        let (cells, bare) = (any.of(&[0, 3]), any.below(4) == 0);
        let changes: Vec<_> = (0..60)
            .map(|_| {
                let count = 1 + any.below(3) / 2;
                (0..count).map(|_| any_change(&mut any)).collect()
            })
            .collect();
        let kept = run(cx, cells, bare, scale, &changes, true);
        let whole = run(cx, cells, bare, scale, &changes, false);
        for (index, (kept, whole)) in kept.iter().zip(&whole).enumerate() {
            let last = &changes[index.saturating_sub(5)..=index];
            let what = format!("seed {seed} at {scale}, {cells} cells, step {index}: {last:?}");
            assert_same(kept, whole, &what);
        }
    }
}

/// A row moves under a pointer at rest in the frame something comes over it:
/// neither it nor the cell in it goes on looking hovered.
#[sumi::test]
fn what_moves_as_something_comes_over_it_is_not_left_hovered(cx: &mut TestAppContext) {
    let steps = [
        vec![Change::Point(80., 60.)],
        vec![Change::ScrollBy(2.)],
        vec![Change::ScrollBy(2.), Change::Cover(100.)],
        vec![Change::Cover(0.), Change::ScrollBy(2.)],
        vec![Change::Cover(100.)],
        vec![Change::Cover(0.)],
    ];
    for cells in [0, 3] {
        same(cx, cells, 2.0, &steps);
    }
}

/// Rows drawn, left out, and drawn anew with other text where that drawing
/// can't be put aside: they come back with that text, not the one before.
#[sumi::test]
fn a_row_does_not_come_back_as_it_was_before_it_was_last_drawn(cx: &mut TestAppContext) {
    let small = Change::Text(Some((9., 12.)));
    // In a scroll view that asks for all its rows, resized on the way.
    let asked_for = [
        vec![Change::ScrollTo(239.)],
        vec![Change::Resize(340.5)],
        vec![small],
        vec![Change::Resize(300.), Change::Render(1, 7)],
    ];
    // In a virtual list, under a pointer.
    let rendered = [
        vec![Change::ScrollTo(133.), Change::Point(40., 43.)],
        vec![Change::Render(9, 16)],
        vec![small],
        vec![Change::Cover(60.), Change::Render(8, 13)],
        vec![Change::Render(16, 21)],
        vec![Change::Render(5, 12)],
    ];
    same(cx, 0, 2.0, &asked_for);
    same(cx, 0, 2.0, &rendered);
}

/// A row whose cells were notified while it was out of view can't be built
/// onto the nodes it kept. What it holds besides the cells (its square) is
/// still where it was, there and each time the row is drawn after.
#[sumi::test]
fn a_row_not_built_onto_its_nodes_keeps_what_is_in_it_in_place(cx: &mut TestAppContext) {
    let steps = [
        vec![Change::Render(1, 11), Change::ScrollTo(183.)],
        vec![Change::Point(150., 40.)],
        vec![Change::ScrollTo(31.)],
        vec![Change::Retint(0x100)],
        vec![Change::ScrollTo(163.)],
        vec![Change::Point(150., 60.)],
        vec![Change::Point(150., 90.)],
    ];
    for scale in [1.0, 1.25, 2.0] {
        same(cx, 3, scale, &steps);
    }
}

#[sumi::test]
fn rows_whose_opacity_changes_as_they_move_are_drawn_under_it(cx: &mut TestAppContext) {
    let steps = [
        vec![Change::Opacity(0.)],
        vec![Change::ScrollBy(1.)],
        vec![Change::Opacity(0.5), Change::Point(150., 40.)],
        vec![Change::ScrollBy(2.), Change::Point(150., 60.)],
        vec![Change::Opacity(1.)],
        vec![Change::ScrollBy(2.)],
    ];
    for scale in [1.0, 1.25, 2.0] {
        same(cx, 3, scale, &steps);
    }
}
