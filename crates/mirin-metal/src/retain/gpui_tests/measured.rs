//! A kept row that is laid out in a frame and not drawn there, as a virtual
//! list does with one whose height it does not know.

use std::{cell::Cell, ops::Range, rc::Rc};

use sumi::{
    canvas, div, prelude::*, px, retained, rgb, size, AnyElement, AvailableSpace, Context, Entity,
    TestAppContext, Window,
};

use super::{assert_same, draw, drawn, Marker};

/// What a frame has: a bar over the rows, the rows drawn, and those that are
/// only measured.
#[derive(Clone, Copy)]
struct Frame {
    bar: bool,
    shown: (usize, usize),
    measured: (usize, usize),
}

struct Rows {
    frame: Rc<Cell<Frame>>,
    markers: Vec<Entity<Marker>>,
    keeps: bool,
}

fn row(index: usize) -> AnyElement {
    div()
        .id(("row", index))
        .h(px(20.0))
        .hover(|style| style.bg(rgb(0xff0000)))
        .bg(rgb(0x101010 * (index as u32 + 1)))
        .child(format!("row {index}"))
        .into_any_element()
}

impl Rows {
    fn row(&self, index: usize) -> AnyElement {
        if !self.keeps {
            return row(index);
        }
        let marker = self.markers[index].entity_id();
        retained(("kept", index), marker, 1, move |_, _| row(index))
            .movable(true)
            .skippable(true)
            .into_any_element()
    }
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.get();
        let rows = |(from, to): (usize, usize)| {
            let rows: Range<usize> = from..to;
            rows.map(|index| self.row(index)).collect::<Vec<_>>()
        };
        let mut measured = rows(frame.measured);
        let measure = canvas(
            move |_, window, cx| {
                for row in &mut measured {
                    let room = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
                    row.layout_as_root(room, window, cx);
                }
            },
            |_, (), _, _| {},
        );
        div()
            .size_full()
            .children(frame.bar.then(|| row(20)))
            .children(rows(frame.shown))
            .child(measure.size_0())
    }
}

fn run(cx: &mut TestAppContext, frames: &[Frame], keeps: bool) -> Vec<Vec<String>> {
    let frame = Rc::new(Cell::new(frames[0]));
    let shared = frame.clone();
    let (view, cx) = cx.add_window_view(move |_, cx| Rows {
        frame: shared,
        markers: (0..8).map(|_| cx.new(|_| Marker)).collect(),
        keeps,
    });
    let after = frames.iter().map(|next| {
        frame.set(*next);
        cx.update(|_, cx| cx.notify(view.entity_id()));
        draw(cx);
        drawn(cx)
    });
    after.collect()
}

#[sumi::test]
fn a_row_only_measured_does_not_come_back_as_another(cx: &mut TestAppContext) {
    let frame = |bar, shown, measured| Frame {
        bar,
        shown,
        measured,
    };
    let none = (0, 0);
    let before = [
        frame(false, (0, 4), none),
        frame(true, (0, 3), (3, 4)),
        frame(true, (0, 3), none),
        frame(true, (0, 4), none),
    ];
    // Drawn right after it was measured, and a frame later.
    for frames in [&[before[0], before[1], before[3]][..], &before] {
        let (kept, whole) = (run(cx, frames, true), run(cx, frames, false));
        for (at, (kept, whole)) in kept.iter().zip(&whole).enumerate() {
            assert_same(kept, whole, &format!("frame {at} of {}", frames.len()));
        }
    }
}
