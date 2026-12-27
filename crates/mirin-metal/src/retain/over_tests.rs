//! A frame drawn over the last one (`over.rs`) is what drawing the window
//! whole gives. Two windows take the same steps; one draws every frame whole
//! and is never drawn over.

use std::sync::mpsc::Receiver;

use sumi::{
    px, size, Entity, Modifiers, MouseButton, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext,
};

use super::over::{self, DrawnWhole};
use crate::events::{EventSender, NativeUiEvent};
use crate::patch::{parse_patch, Document};
use crate::sim::{LayoutMap, LayoutNode};
use crate::tree::parse_tree;
use crate::window::RootView;

const ROWS: usize = 5;
const COLS: usize = 6;

/// xorshift: the same steps every run.
pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

fn card(index: usize, background: &str, border: &str) -> String {
    format!(
        r##""props":{{"id":"card{index}","width":61,"padding":4,"gap":2,"borderWidth":1,"borderColor":"{border}",
        "cornerRadius":5,"background":"{background}","onPress":true,"onHover":{},
        "hoverBackground":"#27272a","pressedBackground":"#3f3f46"}}"##,
        index.is_multiple_of(3),
    )
}

fn name(index: usize, words: &str, color: &str) -> String {
    format!(
        r##"{{"type":"text","props":{{"id":"name{index}","size":11,"color":"{color}"}},"children":["{words}"]}}"##
    )
}

fn row_props(row: usize, background: &str) -> String {
    format!(r#""props":{{"id":"row{row}","direction":"row","gap":3,"background":"{background}"}}"#)
}

fn page() -> String {
    let card = |index: usize| {
        format!(
            r##"{{"type":"view",{},"children":[{},
              {{"type":"view","props":{{"id":"dot{index}","width":6,"height":6,"cornerRadius":3,"background":"#22c55e"}}}}{}]}}"##,
            card(index, "#18181b", "#3f3f46"),
            name(index, "same", "#e4e4e7"),
            // Most are kept themselves (`MIN_NODES`), inside the kept row.
            if index % 4 == 3 {
                String::new()
            } else {
                format!(
                    r##",{{"type":"view","props":{{"id":"tag{index}","width":9,"height":2,"background":"#3f3f46"}}}}"##
                )
            },
        )
    };
    let rows: Vec<String> = (0..ROWS)
        .map(|row| {
            let cards: Vec<String> = (0..COLS).map(|col| card(row * COLS + col)).collect();
            format!(
                r#"{{"type":"view",{},"children":[{}]}}"#,
                row_props(row, "#18181b"),
                cards.join(",")
            )
        })
        .collect();
    format!(
        r##"{{"type":"view","props":{{"id":"root","fill":true,"padding":7,"gap":5}},"children":[
          {{"type":"input","props":{{"id":"query","value":""}}}},
          {{"type":"view","props":{{"id":"grid","flex":1,"gap":3,"clip":true}},"children":[{}]}},
          {{"type":"view","props":{{"id":"over","absolute":true,"top":90,"left":60,"width":120,"height":40,
            "background":"#33445580","opacity":0.5}},"children":[]}}]}}"##,
        rows.join(",")
    )
}

pub(super) struct Page<'a> {
    pub(super) view: Entity<RootView>,
    pub(super) cx: &'a mut VisualTestContext,
    events: Receiver<NativeUiEvent>,
    pub(super) whole: bool,
}

impl<'a> Page<'a> {
    fn open(cx: &'a mut TestAppContext, scale: f32, whole: bool) -> Self {
        Self::open_with(cx, &page(), scale, whole)
    }

    pub(super) fn open_with(
        cx: &'a mut TestAppContext,
        page: &str,
        scale: f32,
        whole: bool,
    ) -> Self {
        let _whole = whole.then(DrawnWhole::begin);
        let (tx, events) = std::sync::mpsc::channel();
        let layout = LayoutMap::default();
        let sender = EventSender::new(tx, layout.clone());
        let tree = parse_tree(page).expect("the page parses");
        let (view, cx) = cx.add_window_view(move |_, cx| {
            RootView::new(Document::new(tree), false, sender, layout, cx)
        });
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(size(px(520.0), px(300.0)));
        cx.run_until_parked();
        let mut page = Self {
            view,
            cx,
            events,
            whole,
        };
        page.settle();
        page
    }

    /// A point in node `id`, `along` further right.
    fn on(&mut self, id: &str, along: f32) -> Point<sumi::Pixels> {
        let view = self.view.clone();
        let bounds = self
            .cx
            .update(|_, cx| view.read(cx).layout.bounds(id).expect("drawn"));
        bounds.origin + sumi::point(px(5.0 + along), px(5.0))
    }

    /// Drawn whole where every frame is to be.
    fn settle(&mut self) {
        self.cx.run_until_parked();
        if self.whole {
            self.cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
    }

    /// A frame from the root, which copies what is kept.
    pub(super) fn draw_again(&mut self) {
        let view = self.view.clone();
        self.cx.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
        self.settle();
    }

    fn patch(&mut self, ops: &str) {
        let ops = parse_patch(&format!(r#"{{"patch":[{ops}]}}"#)).expect("well-formed patch");
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let held = view.apply_patch(ops, cx).expect("the patch applies");
                view.notify_changed(held, window, cx);
            })
        });
        self.settle();
    }

    pub(super) fn drawn(&mut self) -> (Vec<String>, Vec<String>, Vec<LayoutNode>) {
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            (
                window.last_scene_drawn(),
                window.last_scene_stacking(),
                view.read(cx).layout.snapshot(),
            )
        })
    }

    pub(super) fn heard(&self) -> Vec<String> {
        let events = self.events.try_iter();
        events.map(|event| format!("{event:?}")).collect()
    }

    pub(super) fn step(&mut self, step: &Step) {
        match step {
            Step::Move(at) => self.cx.simulate_mouse_move(*at, None, Modifiers::default()),
            Step::Down(at) => {
                self.cx
                    .simulate_mouse_down(*at, MouseButton::Left, Modifiers::default())
            }
            Step::Up(at) => self
                .cx
                .simulate_mouse_up(*at, MouseButton::Left, Modifiers::default()),
            Step::Wheel(position, lines) => self.cx.simulate_event(ScrollEvent {
                position: *position,
                delta: ScrollDelta::Lines(sumi::point(0.0, *lines)),
                ..Default::default()
            }),
            Step::Resize(width, height) => self.cx.simulate_resize(size(px(*width), px(*height))),
            Step::Patch(ops) => return self.patch(ops),
        }
        self.settle();
    }
}

#[derive(Debug)]
pub(super) enum Step {
    Move(Point<sumi::Pixels>),
    Down(Point<sumi::Pixels>),
    Up(Point<sumi::Pixels>),
    Wheel(Point<sumi::Pixels>, f32),
    Resize(f32, f32),
    Patch(String),
}

fn pick(random: &mut Random, at: &mut Point<sumi::Pixels>) -> Step {
    const COLORS: [&str; 4] = ["#1e3a8a", "#18181b", "#7f1d1d", "#18181b80"];
    let index = random.below(ROWS * COLS);
    let set_card = |random: &mut Random, index: usize| {
        let (background, border) = (COLORS[random.below(4)], COLORS[random.below(4)]);
        format!(
            r#"{{"op":"set","id":"card{index}","node":{{"type":"view",{}}}}}"#,
            card(index, background, border)
        )
    };
    let set_name = |words: &str, color: &str| {
        format!(
            r#"{{"op":"set","id":"name{index}","node":{}}}"#,
            name(index, words, color)
        )
    };
    match random.below(14) {
        // A little on, mostly inside what it is over.
        3 => {
            at.x += px(random.below(3) as f32 + 1.0);
            Step::Move(*at)
        }
        0..=2 => {
            *at = sumi::point(
                px(random.below(500) as f32 + 0.5),
                px(random.below(290) as f32),
            );
            Step::Move(*at)
        }
        4 | 5 => Step::Down(*at),
        6 | 7 => Step::Up(*at),
        8 => Step::Patch(set_card(random, index)),
        9 => {
            // The one picked before and the one picked now.
            let other = (index + 1 + random.below(ROWS * COLS - 1)) % (ROWS * COLS);
            Step::Patch(format!(
                "{},{}",
                set_card(random, index),
                set_card(random, other)
            ))
        }
        // What holds other kept subtrees.
        12 | 13 => {
            let (row, color) = (random.below(ROWS), COLORS[random.below(4)]);
            Step::Patch(format!(
                r#"{{"op":"set","id":"row{row}","node":{{"type":"view",{}}}}}"#,
                row_props(row, color)
            ))
        }
        10 => Step::Patch(set_name(
            ["same", "mesa", "a much longer name", ""][random.below(4)],
            "#e4e4e7",
        )),
        _ => Step::Patch(set_name("same", COLORS[random.below(4)])),
    }
}

/// What only one of the two holds.
pub(super) fn assert_same<T: PartialEq + std::fmt::Debug>(over: &[T], whole: &[T], what: &str) {
    if over != whole {
        let only = |a: &[T], b: &[T]| {
            let only = a.iter().filter(|item| !b.contains(item)).take(3);
            only.map(|item| format!("{item:?}")).collect::<Vec<_>>()
        };
        panic!(
            "{what}\nonly drawn over: {:#?}\nonly drawn whole: {:#?}",
            only(over, whole),
            only(whole, over)
        );
    }
}

fn agree_at(cx: &mut TestAppContext, scale: f32, seed: u64) {
    let mut other = cx.clone();
    let mut kept = Page::open(cx, scale, false);
    let mut whole = Page::open(&mut other, scale, true);
    let mut random = Random(seed);
    let mut at = Point::default();
    over::take_drawn_over();
    for turn in 0..250 {
        let step = pick(&mut random, &mut at);
        kept.step(&step);
        whole.step(&step);
        let what = format!("scale {scale}, seed {seed}, step {turn}: {step:?}");
        let (one, other) = (kept.drawn(), whole.drawn());
        assert_same(&one.0, &other.0, &format!("{what}: drawn"));
        assert_same(&one.1, &other.1, &format!("{what}: stacked"));
        assert_same(&one.2, &other.2, &format!("{what}: laid out"));
        assert_same(&kept.heard(), &whole.heard(), &format!("{what}: heard"));
    }
    let drawn_over = over::take_drawn_over();
    assert!(drawn_over > 60, "scale {scale}: only {drawn_over} frames");
}

#[sumi::test]
fn frames_drawn_over_the_last_are_what_whole_ones_are(cx: &mut TestAppContext) {
    for (scale, seed) in [(1.0, 11), (1.25, 23), (1.5, 37), (2.0, 41)] {
        agree_at(cx, scale, seed);
    }
}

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
