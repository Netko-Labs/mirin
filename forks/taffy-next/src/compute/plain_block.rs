//! mirin: block layout for a plain block of plain boxes (`plain::PlainStyle`)
//! in a tree without floats: `block::compute_block_layout`'s steps, less all
//! that such a box can't ask for. It asks its children the same questions in
//! the same order and does the same sums in the same order, so what comes
//! out is the same to the bit. Why each step is what it is, is there.

use super::block::BlockContext;
use super::common::scrollable_overflow::compute_scrollable_overflow_contribution;
use super::plain::{PlainContainer, PlainStyle};
use super::plain_flex::resolve;
use crate::geometry::{Line, Point, Rect, Size};
use crate::style::{AvailableSpace, Contain};
use crate::tree::{
    Baselines, CollapsibleMarginSet, Layout, LayoutInput, LayoutOutput, LayoutPartialTreeExt, NodeId, OofCandidates,
    OofPositioningArea, RequestedAxis, RunMode, SizingMode,
};
use crate::util::sys::f32_max;
use crate::util::MaybeMath;
use crate::{AbsoluteAxis, BlockFormattingContext, LayoutBlockContainer};

/// Whether a plain box shares the formatting context of the block it is in.
#[inline(always)]
fn is_in_same_context(style: &PlainStyle) -> bool {
    style.is_block && !style.is_scroll_container
}

/// Lay `node` out if it and its children are plain, or `None`.
/// `in_context`: whether it is in the formatting context of a block around it.
pub(crate) fn compute_plain_block_layout(
    tree: &mut impl LayoutBlockContainer,
    node: NodeId,
    inputs: &LayoutInput,
    in_context: bool,
) -> Option<LayoutOutput> {
    let &LayoutInput { known_dimensions, parent_size, run_mode, available_space, .. } = inputs;
    let style = tree.get_plain_style(node)?.clone();
    if style.container != PlainContainer::Block || tree.has_floats() {
        return None;
    }
    let is_root = !in_context || style.is_scroll_container;
    let edges = style.padding_border();
    let edges_sum = edges.sum_axes();
    let size = resolve(&style.size, parent_size);
    let min_size = resolve(&style.min_size, parent_size);
    let max_size = resolve(&style.max_size, parent_size);
    let clamped_style_size = if inputs.sizing_mode == SizingMode::InherentSize {
        size.maybe_clamp(min_size, max_size)
    } else {
        Size::NONE
    };
    let min_max_definite_size = min_size.zip_map(max_size, |min, max| match (min, max) {
        (Some(min), Some(max)) if max <= min => Some(min),
        _ => None,
    });
    let known = known_dimensions.or(min_max_definite_size).or(clamped_style_size).maybe_max(edges_sum);
    if run_mode == RunMode::ComputeSize {
        if let Size { width: Some(width), height: Some(height) } = known {
            return Some(LayoutOutput::from_outer_size(Size { width, height }));
        }
        if inputs.axis == RequestedAxis::Horizontal {
            if let Some(width) = known.width {
                return Some(LayoutOutput::from_outer_size(Size { width, height: 0.0 }));
            }
        }
    }

    let &PlainStyle { padding, border, margin, is_scroll_container, .. } = &*style;
    let basis = Size {
        width: known.width,
        height: known.height.filter(|_| inputs.known_dimensions_are_definite.height),
    };
    let collapsible = inputs.vertical_margins_are_collapsible;
    let adjoins = Line {
        start: collapsible.start && !is_scroll_container && padding.top == 0.0 && border.top == 0.0,
        end: collapsible.end && !is_scroll_container && padding.bottom == 0.0 && border.bottom == 0.0,
    };
    let collapses = Line { start: adjoins.start, end: adjoins.end && size.height.is_none() };
    let around = basis.maybe_sub(edges_sum);
    let count = tree.child_count(node);
    for index in 0..count {
        tree.get_plain_style(tree.get_child_id(node, index))?;
    }

    let outer_width = known.width.unwrap_or_else(|| {
        let available = available_space.width.maybe_sub(edges_sum.width);
        (content_width(tree, node, around, available) + edges_sum.width)
            .maybe_clamp(min_size.width, max_size.width)
            .max(edges_sum.width)
    });
    if run_mode == RunMode::ComputeSize {
        if let Some(height) = known.height {
            return Some(LayoutOutput::from_outer_size(Size { width: outer_width, height }));
        }
        if inputs.axis == RequestedAxis::Horizontal {
            return Some(LayoutOutput::from_outer_size(Size { width: outer_width, height: 0.0 }));
        }
    }
    let percent_height = basis.height.or(if inputs.sizing_mode == SizingMode::InherentSize {
        size.height.maybe_max(min_size.height)
    } else {
        None
    });

    let inner_width = (outer_width - edges_sum.width).max(0.0);
    let parent_size = Size { width: Some(inner_width), height: percent_height.maybe_sub(edges_sum.height) };
    let mut overflow_rect = Rect::ZERO;
    let mut y = edges.top;
    let mut first_top = CollapsibleMarginSet::ZERO;
    let mut active = CollapsibleMarginSet::ZERO;
    let mut is_first = true;
    let mut baseline: Option<f32> = None;
    let mut all_collapse_through = true;
    let mut candidates = OofCandidates::new();
    for index in 0..count {
        let child = tree.get_child_id(node, index);
        let item = tree.get_plain_style(child)?.clone();
        let item_size = resolve(&item.size, around);
        let item_min_size = resolve(&item.min_size, around);
        let item_max_size = resolve(&item.max_size, around);
        let is_in_same_context = is_in_same_context(&item);
        let stretch_width = (inner_width - item.margin.horizontal_axis_sum()).max(0.0);
        let mut offset = 0.0;
        if !is_in_same_context && (!is_first || !collapses.start) {
            offset = active.collapse_with_margin(item.margin.top).resolve();
        }
        let inputs = LayoutInput {
            run_mode,
            sizing_mode: SizingMode::InherentSize,
            axis: RequestedAxis::Both,
            known_dimensions: Size {
                width: Some(
                    item_size.width.unwrap_or(stretch_width).maybe_clamp(item_min_size.width, item_max_size.width),
                ),
                height: item_size.height,
            }
            .maybe_clamp(item_min_size, item_max_size),
            known_dimensions_are_definite: Size { width: true, height: true },
            parent_size,
            available_space: Size {
                width: AvailableSpace::Definite(stretch_width),
                height: AvailableSpace::MaxContent,
            },
            vertical_margins_are_collapsible: if is_in_same_context { Line::TRUE } else { Line::FALSE },
        };
        let mut output = if is_in_same_context && tree.child_count(child) > 0 {
            // Without floats all a context tells a block is that it is not the first of one.
            let mut context = BlockFormattingContext::new();
            let mut context = context.root_block_context();
            let mut context: BlockContext<'_> = context.sub_context(0.0, [0.0, 0.0]);
            tree.compute_block_child_layout(child, inputs, Some(&mut context))
        } else {
            tree.compute_child_layout(child, inputs)
        };
        let top = output.top_margin.collapse_with_margin(item.margin.top);
        let bottom = output.bottom_margin.collapse_with_margin(item.margin.bottom);
        if is_in_same_context && (!is_first || !collapses.start) {
            offset = active.collapse_with_set(top).resolve();
        }
        let location = Point { x: edges.left + item.margin.left, y: y + offset };
        if baseline.is_none() {
            let height = output.size.height;
            let inner = match item.overflow.y.is_scroll_container() {
                true => Some(output.baselines.first.unwrap_or(height).min(height).max(0.0)),
                false => output.baselines.first,
            };
            baseline = inner.map(|inner| location.y + inner);
        }
        if run_mode == RunMode::PerformLayout {
            let layout = Layout {
                order: index as u32,
                size: output.size,
                scrollable_overflow_rect: output.scrollable_overflow_rect,
                scrollbar_size: Size::ZERO,
                location,
                padding: item.padding,
                border: item.border,
                margin: item.margin,
            };
            tree.set_unrounded_layout(child, &layout);
            if !output.oof_candidates.is_empty() {
                output.oof_candidates.translate(location);
                candidates.append(&mut output.oof_candidates);
            }
        }
        overflow_rect = overflow_rect.union(compute_scrollable_overflow_contribution(
            Point { x: location.x - border.left, y: location.y - border.top },
            output.size,
            output.scrollable_overflow_rect,
            item.overflow,
            Contain::NONE,
            is_scroll_container,
        ));
        if is_first {
            first_top = first_top.collapse_with_set(top);
            if output.margins_can_collapse_through {
                first_top = first_top.collapse_with_set(bottom);
            } else {
                is_first = false;
            }
        }
        if output.margins_can_collapse_through {
            active = active.collapse_with_set(top).collapse_with_set(bottom);
        } else {
            all_collapse_through = false;
            y = location.y + output.size.height;
            active = bottom;
        }
    }
    y += edges.bottom + if collapses.end { 0.0 } else { active.resolve() };
    let content_height = f32_max(0.0, y);

    let outer_height = known
        .height
        .unwrap_or(content_height.maybe_clamp(min_size.height, max_size.height))
        .max(edges_sum.height);
    let is_least_high = matches!(min_size.height, Some(least) if least > 0.0 && least >= outer_height);
    let has_edges = padding.top > 0.0 || padding.bottom > 0.0 || border.top > 0.0 || border.bottom > 0.0;
    let mut output = LayoutOutput {
        size: Size { width: outer_width, height: outer_height },
        scrollable_overflow_rect: Rect::ZERO,
        baselines: Baselines::from_first(baseline),
        top_margin: if collapses.start { first_top } else { CollapsibleMarginSet::from_margin(margin.top) },
        bottom_margin: if collapses.end && !is_least_high {
            active
        } else {
            CollapsibleMarginSet::from_margin(margin.bottom)
        },
        margins_can_collapse_through: !is_root && !has_edges && outer_height == 0.0 && all_collapse_through,
        oof_candidates: OofCandidates::NONE,
        oof_positioning_area: None,
    };
    if run_mode == RunMode::ComputeSize {
        return Some(output);
    }
    output.oof_candidates = candidates;
    if is_scroll_container {
        overflow_rect.right += padding.right;
        overflow_rect.bottom += padding.bottom;
    }
    output.scrollable_overflow_rect = overflow_rect;
    output.oof_positioning_area = Some(OofPositioningArea {
        size: output.size - border.sum_axes(),
        offset: Point { x: border.left, y: border.top },
    });
    Some(output)
}

/// `block::determine_content_based_container_width`.
#[inline]
fn content_width(
    tree: &mut impl LayoutBlockContainer,
    node: NodeId,
    around: Size<Option<f32>>,
    available: AvailableSpace,
) -> f32 {
    let mut widest = 0.0;
    for index in 0..tree.child_count(node) {
        let child = tree.get_child_id(node, index);
        let Some(item) = tree.get_plain_style(child).cloned() else { continue };
        let known = resolve(&item.size, around)
            .maybe_clamp(resolve(&item.min_size, around), resolve(&item.max_size, around));
        let margins = item.margin.horizontal_axis_sum();
        let width = known.width.unwrap_or_else(|| {
            tree.measure_child_size(
                child,
                known,
                Size::NONE,
                Size { width: available.maybe_sub(margins), height: AvailableSpace::MinContent },
                SizingMode::InherentSize,
                AbsoluteAxis::Horizontal,
                if is_in_same_context(&item) { Line::TRUE } else { Line::FALSE },
            )
        });
        widest = f32_max(widest, f32_max(width, item.padding_border().horizontal_axis_sum()) + margins);
    }
    widest
}
