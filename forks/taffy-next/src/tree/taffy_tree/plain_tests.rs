//! mirin: the solvers for plain boxes (`compute::plain`) must give what the
//! general algorithms give, to the bit: random trees of boxes, plain and
//! not, laid out by both, from nothing and again after changes.
// conventions: >300 lines — the random trees its tests share; split when next touched

use super::*;
use crate::style::{
    AlignContent, AlignItems, Direction, FlexDirection, FlexWrap, JustifyContent, Overflow, Position, TextAlign,
};
use crate::style_helpers::*;
use crate::{Dimension, LengthPercentageAuto, Point, Rect};

std::thread_local! {
    /// Lay plain boxes out the general way.
    pub(crate) static GENERAL_ONLY: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
    /// How often a solver for plain boxes answered.
    pub(crate) static SOLVED: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

/// A small deterministic generator (an LCG), so failures reproduce.
pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }

    pub(super) fn one_in(&mut self, n: u32) -> bool {
        self.next() % n == 0
    }

    /// A length, half of the time a whole one.
    pub(super) fn length(&mut self, high: f32) -> f32 {
        let value = (self.next() % 10_000) as f32 / 10_000.0 * high;
        if self.one_in(2) {
            value.round()
        } else {
            value
        }
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.next() as usize % of.len()]
    }
}

/// A text-like leaf: `chars` glyphs 7.3 px wide in words of five, lines 11.5 px.
fn measure(known: Size<Option<f32>>, available: Size<AvailableSpace>, chars: Option<&mut usize>) -> Size<f32> {
    let Some(chars) = chars.map(|chars| *chars as f32) else {
        return Size::ZERO;
    };
    let full = chars * 7.3;
    let word = full.min(36.5);
    let width = known.width.unwrap_or(match available.width {
        AvailableSpace::MinContent => word,
        AvailableSpace::MaxContent => full,
        AvailableSpace::Definite(width) => full.min(width).max(word),
    });
    let lines = (full / width.max(1.0)).ceil().max(1.0);
    Size { width, height: known.height.unwrap_or(lines * 11.5) }
}

fn some_size(random: &mut Random, high: f32) -> LengthPercentageAuto {
    match random.next() % 8 {
        0..=4 => length(random.length(high)),
        5 => LengthPercentageAuto::percent(random.pick(&[0.0, 0.3, 0.5, 1.0])),
        _ => auto(),
    }
}

/// `odd`: one time in how many a box asks for what no plain box does.
pub(super) fn style(random: &mut Random, odd: u32) -> Style {
    let mut style = Style {
        display: random.pick(&[Display::Flex, Display::Flex, Display::Flex, Display::Block, Display::Block]),
        position: Position::Relative,
        flex_direction: random.pick(&[FlexDirection::Row, FlexDirection::Column]),
        ..Default::default()
    };
    if random.one_in(3) {
        style.size.width = some_size(random, 120.0).into();
    }
    if random.one_in(3) {
        style.size.height = some_size(random, 60.0).into();
    }
    if random.one_in(6) {
        style.min_size = Size { width: some_size(random, 80.0), height: some_size(random, 40.0) };
    }
    if random.one_in(6) {
        style.max_size = Size { width: some_size(random, 90.0), height: some_size(random, 50.0) };
    }
    if random.one_in(3) {
        let edge = |random: &mut Random| if random.one_in(3) { 0.0 } else { random.length(9.0) };
        style.padding =
            Rect { left: edge(random), right: edge(random), top: edge(random), bottom: edge(random) }.map(length);
    }
    if random.one_in(5) {
        style.border = Rect::length(random.pick(&[1.0, 1.5]));
    }
    if random.one_in(4) {
        let edge = |random: &mut Random| random.length(16.0) - 4.0;
        style.margin =
            Rect { left: edge(random), right: edge(random), top: edge(random), bottom: edge(random) }.map(length);
    }
    if random.one_in(3) {
        style.gap = Size { width: length(random.length(7.0)), height: length(random.length(7.0)) };
    }
    if random.one_in(3) {
        style.flex_grow = random.pick(&[0.4, 1.0, 2.0]);
    }
    style.flex_shrink = random.pick(&[0.0, 1.0, 1.0, 0.3]);
    if random.one_in(5) {
        style.flex_basis = random.pick(&[Dimension::percent(0.0), Dimension::percent(0.4), Dimension::length(23.0)]);
    }
    if random.one_in(5) {
        let overflow = random.pick(&[Overflow::Hidden, Overflow::Clip, Overflow::Scroll]);
        style.overflow = Point { x: overflow, y: if random.one_in(3) { Overflow::Visible } else { overflow } };
    }
    if random.one_in(2) {
        style.align_items =
            random.pick(&[AlignItems::CENTER, AlignItems::FLEX_START, AlignItems::FLEX_END, AlignItems::END]);
    }
    if random.one_in(6) {
        style.align_self = Some(random.pick(&[AlignItems::CENTER, AlignItems::STRETCH, AlignItems::START]));
    }
    if random.one_in(2) {
        style.justify_content = random.pick(&[
            JustifyContent::CENTER,
            JustifyContent::SPACE_BETWEEN,
            JustifyContent::SPACE_AROUND,
            JustifyContent::SPACE_EVENLY,
            JustifyContent::FLEX_END,
            JustifyContent::STRETCH,
        ]);
    }
    if random.one_in(6) {
        style.align_content = random.pick(&[AlignContent::STRETCH, AlignContent::FLEX_START, AlignContent::START]);
    }
    if random.one_in(8) {
        style.position = Position::Static;
    }
    if odd < 10 && random.one_in(odd) {
        style.align_items = AlignItems::BASELINE;
    } else if random.one_in(odd) {
        match random.next() % 14 {
            0 => style.display = Display::None,
            1 => style.display = Display::Grid,
            2 => {
                style.position = Position::Absolute;
                style.inset.left = length(random.length(20.0));
            }
            3 => style.margin.left = auto(),
            4 => style.margin.top = LengthPercentageAuto::percent(0.1),
            5 => style.aspect_ratio = Some(1.5),
            6 => style.flex_wrap = FlexWrap::Wrap,
            7 => style.direction = Direction::Rtl,
            8 => style.align_items = AlignItems::BASELINE,
            9 => style.size.width = random.pick(&[Dimension::fit_content(), Dimension::min_content()]),
            10 => style.inset.top = length(3.0),
            11 => style.align_content = random.pick(&[AlignContent::CENTER, AlignContent::END]),
            12 => style.scrollbar_width = 6.0,
            _ => style.text_align = TextAlign::LegacyCenter,
        }
    }
    style
}

pub(super) fn some_node(taffy: &mut TaffyTree<usize>, random: &mut Random, odd: u32, depth: u32) -> NodeId {
    let style = style(random, odd);
    if depth == 0 || random.one_in(3) {
        return match random.one_in(6) {
            true => taffy.new_leaf(style).unwrap(),
            false => taffy.new_leaf_with_context(style, random.next() as usize % 24 + 1).unwrap(),
        };
    }
    let count = random.pick(&[1, 1, 2, 3, 6]);
    let children: Vec<NodeId> = (0..count).map(|_| some_node(taffy, random, odd, depth - 1)).collect();
    taffy.new_with_children(style, &children).unwrap()
}

pub(super) fn lay_out(taffy: &mut TaffyTree<usize>, root: NodeId, available: Size<AvailableSpace>) {
    taffy.compute_layout_with_measure(root, available, answer).unwrap();
}

/// What a leaf says.
pub(super) fn answer(inputs: LayoutInput, _: NodeId, context: Option<&mut usize>, style: &Style) -> LayoutOutput {
    let chars = context.as_deref().copied();
    let mut output = compute_leaf_layout(inputs, style, |_, _| 0.0, |known, available| measure(known, available, context));
    // Every other text says where its baseline is.
    if chars.is_some_and(|chars| chars % 2 == 0) {
        output.baselines.first = Some(8.75);
    }
    output
}

fn assert_same(plain: &TaffyTree<usize>, general: &TaffyTree<usize>, node: NodeId, seed: u64) {
    assert_eq!(plain.unrounded_layout(node), general.unrounded_layout(node), "seed {seed}, {node:?}");
    assert_eq!(plain.hoisted_children(node), general.hoisted_children(node), "seed {seed}, {node:?}");
    for child in plain.children(node).unwrap() {
        assert_same(plain, general, child, seed);
    }
}

fn some_space(random: &mut Random) -> AvailableSpace {
    match random.next() % 5 {
        0 => AvailableSpace::MinContent,
        1 => AvailableSpace::MaxContent,
        _ => AvailableSpace::Definite(random.length(400.0)),
    }
}

/// Lays the same tree out with the solvers for plain boxes and without,
/// changing it in between, and compares every node's layout.
fn compare(seed: u64, odd: u32) {
    let mut random = Random(seed);
    let mut plain: TaffyTree<usize> = TaffyTree::new();
    plain.disable_rounding();
    let root = some_node(&mut plain, &mut random, odd, 4);
    let mut general = plain.clone();
    for _ in 0..4 {
        let available = Size { width: some_space(&mut random), height: some_space(&mut random) };
        lay_out(&mut plain, root, available);
        GENERAL_ONLY.with(|only| only.set(true));
        lay_out(&mut general, root, available);
        GENERAL_ONLY.with(|only| only.set(false));
        assert_same(&plain, &general, root, seed);

        let mut node = root;
        while let Some(child) = {
            let children = plain.children(node).unwrap();
            (!children.is_empty() && !random.one_in(4)).then(|| random.pick(&children))
        } {
            node = child;
        }
        let changed = style(&mut random, odd);
        plain.set_style(node, changed.clone()).unwrap();
        general.set_style(node, changed).unwrap();
    }
}

#[test]
fn plain_boxes_lay_out_as_the_general_algorithms_lay_them_out() {
    SOLVED.with(|solved| solved.set(0));
    for seed in 0..12_000 {
        compare(seed, 1_000_000);
    }
    assert!(SOLVED.with(|solved| solved.get()) > 100_000, "the solvers were hardly asked");
}

#[test]
fn texts_with_a_baseline_stand_where_the_general_algorithms_put_them() {
    for seed in 0..4_000 {
        compare(seed + 2_000_000, 1_000_003);
        compare(seed + 9_000_000, 5);
    }
}

#[test]
fn trees_with_other_boxes_in_them_do_too() {
    for seed in 0..12_000 {
        compare(seed + 1_000_000, 12);
    }
}

#[test]
fn a_block_in_a_block_keeps_its_margins_collapsing() {
    let mut taffy: TaffyTree<usize> = TaffyTree::new();
    let block = |top: f32, bottom: f32| Style {
        display: Display::Block,
        margin: Rect { left: length(0.0), right: length(0.0), top: length(top), bottom: length(bottom) },
        ..Default::default()
    };
    let text = taffy.new_leaf_with_context(block(10.0, 0.0), 3).unwrap();
    let inner = taffy.new_with_children(block(6.0, 4.0), &[text]).unwrap();
    let below = taffy.new_leaf_with_context(block(7.0, 0.0), 3).unwrap();
    let root = taffy.new_with_children(block(0.0, 0.0), &[inner, below]).unwrap();
    lay_out(&mut taffy, root, Size::MAX_CONTENT);
    assert_eq!(taffy.unrounded_layout(inner).location.y, 10.0);
    assert_eq!(taffy.unrounded_layout(below).location.y, 10.0 + 11.5 + 7.0);
}

/// `remove_all` leaves what `remove` for each node does, whatever the order,
/// and a subtree another parent took before its own went stays whole.
#[test]
fn removing_many_nodes_is_removing_each() {
    for seed in 0..500 {
        let mut random = Random(seed);
        let mut each: TaffyTree<usize> = TaffyTree::new();
        each.disable_rounding();
        let old: Vec<NodeId> = (0..4).map(|_| some_node(&mut each, &mut random, 1_000_000, 3)).collect();
        let kept = some_node(&mut each, &mut random, 1_000_000, 2);
        let stays = each.new_with_children(Style::default(), &old).unwrap();
        let goes = each.new_with_children(Style::default(), &[kept]).unwrap();
        let root = each.new_with_children(Style::default(), &[stays, kept]).unwrap();
        lay_out(&mut each, root, Size::MAX_CONTENT);
        let mut leaving = vec![goes];
        for top in &old[..random.next() as usize % 4] {
            let mut below = vec![*top];
            while let Some(node) = below.pop() {
                below.extend(each.children(node).unwrap());
                let at = random.next() as usize % (leaving.len() + 1);
                leaving.insert(at, node);
            }
        }
        let mut all = each.clone();
        for node in &leaving {
            each.remove(*node).unwrap();
        }
        all.remove_all(leaving.iter().copied());
        assert_eq!(all.total_node_count(), each.total_node_count(), "seed {seed}");
        assert_eq!(all.children(stays), each.children(stays), "seed {seed}");
        assert_eq!(all.parent(kept), Some(root));
        assert_eq!(all.dirty(root), each.dirty(root));
        lay_out(&mut each, root, Size::MAX_CONTENT);
        lay_out(&mut all, root, Size::MAX_CONTENT);
        assert_same(&all, &each, root, seed);
    }
}
