//! mirin: the flexbox algorithm for a plain container of plain boxes on one
//! line (`plain::PlainStyle`): `flexbox::compute_flexbox_layout`'s steps,
//! less all that such a box can't ask for. It asks its children the same
//! questions in the same order and does the same sums in the same order, so
//! what comes out is the same to the bit. The steps' names, and why each is
//! what it is, are there.
// conventions: >300 lines — one algorithm, its steps in `flexbox.rs`'s order; split when next touched

use super::common::alignment::{apply_alignment_fallback, compute_alignment_offset};
use super::common::scrollable_overflow::compute_scrollable_overflow_contribution;
use super::flexbox::{is_measuring_every_minimum, sum_axis_gaps};
use super::plain::{PlainContainer, PlainLength, PlainStyle};
use crate::geometry::{Line, Point, Rect, Size};
use crate::style::{
    AlignContentKeyword, AlignItemsKeyword, AvailableSpace, Contain, FlexDirection, JustifyContent, Overflow,
};
use crate::style_helpers::{TaffyMaxContent, TaffyMinContent};
use crate::tree::{
    Baselines, Layout, LayoutInput, LayoutOutput, LayoutPartialTree, LayoutPartialTreeExt, NodeId, OofCandidates,
    OofPositioningArea, RequestedAxis, RunMode, SizingMode,
};
use crate::util::sys::{f32_max, Rc};
use crate::util::MaybeMath;

/// One child, and what the steps find out about it.
struct Item {
    node: NodeId,
    style: Rc<PlainStyle>,
    order: u32,
    size: Size<Option<f32>>,
    min_size: Size<Option<f32>>,
    max_size: Size<Option<f32>>,
    align: AlignItemsKeyword,
    /// Whether its cross size is `auto`.
    is_cross_auto: bool,
    is_flex_basis_definite: bool,
    flex_basis: f32,
    inner_flex_basis: f32,
    minimum_main: f32,
    is_frozen: bool,
    hypothetical_inner_main: f32,
    hypothetical_outer_main: f32,
    hypothetical_inner_cross: f32,
    hypothetical_outer_cross: f32,
    target_main: f32,
    outer_target_main: f32,
    target_cross: f32,
    outer_target_cross: f32,
    offset_main: f32,
    candidates: OofCandidates,
}

/// The container, as its style and what it was asked make it.
struct Constants {
    min_size: Size<Option<f32>>,
    max_size: Size<Option<f32>>,
    border: Rect<f32>,
    content_box_inset: Rect<f32>,
    inset_sum: Size<f32>,
    gap: Size<f32>,
    justify_content: JustifyContent,
    stretches_line: bool,
    is_scroll_container: bool,
    node_outer_size: Size<Option<f32>>,
    node_inner_size: Size<Option<f32>>,
    is_known_main_definite: bool,
    has_definite_main: bool,
    has_definite_cross: bool,
    is_cross_space_definite: bool,
    container_size: Size<f32>,
    inner_container_main: f32,
}

/// The children of a plain container: rarely many, so kept in place.
type Items = smallvec::SmallVec<[Item; 4]>;

/// The axis along (`Row`) or down (`Column`), known when compiled.
#[inline(always)]
fn direction<const IS_ROW: bool>() -> FlexDirection {
    if IS_ROW {
        FlexDirection::Row
    } else {
        FlexDirection::Column
    }
}

#[inline(always)]
pub(crate) fn resolve(size: &Size<PlainLength>, around: Size<Option<f32>>) -> Size<Option<f32>> {
    Size { width: size.width.resolve(around.width), height: size.height.resolve(around.height) }
}

/// Lay `node` out if it and its children are plain, or `None`.
#[inline]
pub(crate) fn compute_plain_flex_layout<Tree: LayoutPartialTree>(
    tree: &mut Tree,
    node: NodeId,
    inputs: &LayoutInput,
) -> Option<LayoutOutput> {
    let style = tree.get_plain_style(node)?;
    match style.container {
        PlainContainer::Row => compute::<Tree, true>(tree, node, inputs),
        PlainContainer::Column => compute::<Tree, false>(tree, node, inputs),
        _ => None,
    }
}

/// `flexbox::compute_flexbox_layout`.
fn compute<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &mut Tree,
    node: NodeId,
    inputs: &LayoutInput,
) -> Option<LayoutOutput> {
    let &LayoutInput { known_dimensions, parent_size, run_mode, .. } = inputs;
    let style = tree.get_plain_style(node)?;
    let padding_border_sum = style.padding.sum_axes() + style.border.sum_axes();
    let min_size = resolve(&style.min_size, parent_size);
    let max_size = resolve(&style.max_size, parent_size);
    let clamped_style_size = if inputs.sizing_mode == SizingMode::InherentSize {
        resolve(&style.size, parent_size).maybe_clamp(min_size, max_size)
    } else {
        Size::NONE
    };
    let min_max_definite_size = min_size.zip_map(max_size, |min, max| match (min, max) {
        (Some(min), Some(max)) if max <= min => Some(min),
        _ => None,
    });
    let known = known_dimensions.or(min_max_definite_size.or(clamped_style_size).maybe_max(padding_border_sum));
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
    let are_definite = inputs
        .known_dimensions_are_definite
        .zip_map(known_dimensions, |is_definite, known_dimension| is_definite || known_dimension.is_none());
    let inputs = LayoutInput { known_dimensions: known, known_dimensions_are_definite: are_definite, ..*inputs };
    let mut output = compute_preliminary::<Tree, IS_ROW>(tree, node, &inputs, min_size, max_size)?;
    if known.width.is_none() {
        let width = output.size.width;
        let at_bound = |bound: Option<f32>| {
            bound.is_some_and(|bound| (f32_max(bound, padding_border_sum.width) - width).abs() < 0.001)
        };
        if at_bound(min_size.width) || at_bound(max_size.width) {
            let known_dimensions = Size { width: Some(width), height: known.height };
            let inputs = LayoutInput { known_dimensions, ..inputs };
            output = compute_preliminary::<Tree, IS_ROW>(tree, node, &inputs, min_size, max_size)?;
        }
    }
    Some(output)
}

/// `flexbox::generate_anonymous_flex_items`; `None` when a child is not plain.
#[inline]
fn generate_items<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &Tree,
    node: NodeId,
    align_items: AlignItemsKeyword,
    constants: &Constants,
) -> Option<Items> {
    let dir = direction::<IS_ROW>();
    let around = if constants.is_known_main_definite {
        constants.node_inner_size
    } else {
        constants.node_inner_size.with_main(dir, None)
    };
    let mut items = Items::new();
    for (index, child) in tree.child_ids(node).enumerate() {
        let style = tree.get_plain_style(child)?;
        items.push(Item {
            node: child,
            style: style.clone(),
            order: index as u32,
            size: resolve(&style.size, around),
            min_size: resolve(&style.min_size, around),
            max_size: resolve(&style.max_size, around),
            align: style.align_self.unwrap_or(align_items),
            is_cross_auto: style.size.cross(dir) == PlainLength::Auto,
            is_flex_basis_definite: false,
            flex_basis: 0.0,
            inner_flex_basis: 0.0,
            minimum_main: 0.0,
            is_frozen: false,
            hypothetical_inner_main: 0.0,
            hypothetical_outer_main: 0.0,
            hypothetical_inner_cross: 0.0,
            hypothetical_outer_cross: 0.0,
            target_main: 0.0,
            outer_target_main: 0.0,
            target_cross: 0.0,
            outer_target_cross: 0.0,
            offset_main: 0.0,
            candidates: OofCandidates::NONE,
        });
    }
    Some(items)
}

/// `flexbox::compute_preliminary`.
fn compute_preliminary<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &mut Tree,
    node: NodeId,
    inputs: &LayoutInput,
    min_size: Size<Option<f32>>,
    max_size: Size<Option<f32>>,
) -> Option<LayoutOutput> {
    let dir = direction::<IS_ROW>();
    let &LayoutInput { known_dimensions, available_space, run_mode, .. } = inputs;
    let are_definite = inputs.known_dimensions_are_definite;
    let style = tree.get_plain_style(node)?.clone();
    let content_box_inset = style.padding_border();
    let inset_sum = content_box_inset.sum_axes();
    let has_definite_cross = are_definite.cross(dir) && known_dimensions.cross(dir).is_some();
    let mut constants = Constants {
        min_size,
        max_size,
        border: style.border,
        content_box_inset,
        inset_sum,
        gap: style.gap,
        justify_content: match style.justify_content {
            JustifyContent { keyword: AlignContentKeyword::Normal, .. } => JustifyContent::FLEX_START,
            justify_content => justify_content,
        },
        stretches_line: style.stretches_line,
        is_scroll_container: style.is_scroll_container,
        node_outer_size: known_dimensions,
        node_inner_size: known_dimensions.maybe_sub(inset_sum),
        is_known_main_definite: are_definite.main(dir),
        has_definite_main: are_definite.main(dir) && known_dimensions.main(dir).is_some(),
        has_definite_cross,
        is_cross_space_definite: has_definite_cross
            || matches!(available_space.cross(dir), AvailableSpace::Definite(_)),
        container_size: Size::ZERO,
        inner_container_main: 0.0,
    };
    let can_stretch = IS_ROW
        && matches!(constants.justify_content.keyword, AlignContentKeyword::Start | AlignContentKeyword::FlexStart)
        && style.overflow == Point { x: Overflow::Visible, y: Overflow::Visible }
        && !style.has_percent_size;
    let align_items = style.align_items;
    let mut items = generate_items::<Tree, IS_ROW>(tree, node, align_items, &constants)?;
    let items = items.as_mut_slice();

    let space = |known: Option<f32>, available: AvailableSpace, inset: f32| match known {
        Some(known) => AvailableSpace::Definite((known - inset).max(0.0)),
        None => available.maybe_sub(inset).maybe_max(0.0),
    };
    let available_space = Size {
        width: space(known_dimensions.width, available_space.width, inset_sum.width),
        height: space(known_dimensions.height, available_space.height, inset_sum.height),
    };
    determine_flex_base_size::<Tree, IS_ROW>(tree, &constants, available_space, items);

    if let Some(inner_main) = constants.node_inner_size.main(dir) {
        constants.inner_container_main = inner_main;
        constants.container_size.set_main(dir, inner_main + inset_sum.main(dir));
    } else {
        determine_container_main_size::<Tree, IS_ROW>(tree, available_space, items, &mut constants);
        constants.node_inner_size.set_main(dir, Some(constants.inner_container_main));
        constants.node_outer_size.set_main(dir, Some(constants.container_size.main(dir)));
    }
    let bound = if can_stretch { stretch_bound(tree, items, &constants) } else { None };
    tree.set_stretch_bound(node, bound);

    if run_mode == RunMode::ComputeSize {
        let is_main_all = match inputs.axis {
            RequestedAxis::Horizontal => IS_ROW,
            RequestedAxis::Vertical => !IS_ROW,
            RequestedAxis::Both => false,
        };
        if is_main_all {
            let size = Size::ZERO.with_main(dir, constants.container_size.main(dir));
            return Some(LayoutOutput::from_outer_size(size));
        }
    }

    let node_inner_main = constants.node_inner_size.main(dir);
    resolve_flexible_lengths(items, constants.gap.main(dir), node_inner_main, dir);
    determine_hypothetical_cross_size::<Tree, IS_ROW>(tree, items, &constants, available_space);
    let line_cross_size = line_cross_size::<IS_ROW>(items, known_dimensions, &constants);
    for child in items.iter_mut() {
        let margin_cross = child.style.margin.cross_axis_sum(dir);
        child.target_cross = if child.align == AlignItemsKeyword::Stretch && child.is_cross_auto {
            (line_cross_size - margin_cross)
                .max(0.0)
                .maybe_clamp(child.min_size.cross(dir), child.max_size.cross(dir))
        } else {
            child.hypothetical_inner_cross
        };
        child.outer_target_cross = child.target_cross + margin_cross;
    }
    distribute_remaining_free_space(items, constants.gap.main(dir), &constants);
    let outer_cross = known_dimensions
        .cross(dir)
        .unwrap_or(line_cross_size + inset_sum.cross(dir))
        .maybe_clamp(min_size.cross(dir), max_size.cross(dir))
        .max(inset_sum.cross(dir));
    constants.container_size.set_cross(dir, outer_cross);
    if run_mode == RunMode::ComputeSize {
        return Some(LayoutOutput::from_outer_size(constants.container_size));
    }

    let (overflow_rect, baseline) = final_layout_pass::<Tree, IS_ROW>(tree, items, line_cross_size, &constants);
    let mut candidates = OofCandidates::new();
    for item in items.iter_mut() {
        if !item.candidates.is_empty() {
            candidates.append(&mut item.candidates);
        }
    }
    let mut output = LayoutOutput::from_sizes_and_baselines(
        constants.container_size,
        overflow_rect,
        Baselines::from_first(baseline),
    );
    output.oof_candidates = candidates;
    output.oof_positioning_area = Some(OofPositioningArea {
        size: constants.container_size - constants.border.sum_axes(),
        offset: Point { x: constants.border.left, y: constants.border.top },
    });
    Some(output)
}

/// `flexbox::compute_stretch_bound`, of a container that may have one.
fn stretch_bound<Tree: LayoutPartialTree>(tree: &Tree, items: &[Item], constants: &Constants) -> Option<f32> {
    for item in items {
        let style = tree.get_plain_style(item.node)?;
        if item.style.flex_grow != 0.0 || style.has_percent_size || (style.is_static && tree.child_count(item.node) > 0) {
            return None;
        }
    }
    let gaps = sum_axis_gaps(constants.gap.width, items.len());
    let sum: f32 = items.iter().map(|item| item.hypothetical_outer_main).sum();
    Some(gaps + sum + constants.inset_sum.width)
}

/// `flexbox::determine_flex_base_size`.
#[inline]
fn determine_flex_base_size<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &mut Tree,
    constants: &Constants,
    available_space: Size<AvailableSpace>,
    items: &mut [Item],
) {
    let dir = direction::<IS_ROW>();
    let cross_parent = constants.node_inner_size.cross(dir);
    let parent_size = Size::from_cross(dir, cross_parent);
    let percent_main =
        if constants.is_known_main_definite { constants.node_inner_size.main(dir) } else { None };
    for child in items.iter_mut() {
        let margin_cross = child.style.margin.cross_axis_sum(dir);
        let min_cross = child.min_size.cross(dir);
        let max_cross = child.max_size.cross(dir);
        let cross_space = match available_space.cross(dir) {
            AvailableSpace::Definite(available) => AvailableSpace::Definite(
                (cross_parent.unwrap_or(available) - margin_cross).max(0.0).maybe_clamp(min_cross, max_cross),
            ),
            AvailableSpace::MinContent => min_cross.map_or(AvailableSpace::MinContent, AvailableSpace::Definite),
            AvailableSpace::MaxContent => max_cross.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
        };
        let mut known = Size::NONE.with_cross(dir, child.size.cross(dir).maybe_clamp(min_cross, max_cross));
        if child.align == AlignItemsKeyword::Stretch && known.cross(dir).is_none() {
            known.set_cross(dir, cross_space.into_option());
        }
        if !IS_ROW && child.align != AlignItemsKeyword::Stretch && known.cross(dir).is_none() {
            if let AvailableSpace::Definite(available) = cross_space {
                let available = (available - margin_cross).max(0.0);
                let max_content = measure_cross(tree, child.node, known, parent_size, Size::MAX_CONTENT, dir);
                let fit = if max_content > available {
                    measure_cross(tree, child.node, known, parent_size, Size::MIN_CONTENT, dir).max(available)
                } else {
                    max_content
                };
                known.set_cross(dir, Some(fit.maybe_clamp(min_cross, max_cross)));
            }
        }

        let basis = child.style.flex_basis.resolve(percent_main).or_else(|| match child.style.flex_basis {
            PlainLength::Auto => child.size.main(dir),
            _ => None,
        });
        child.is_flex_basis_definite = basis.is_some();
        let flex_basis = basis.unwrap_or_else(|| {
            let main_space = if available_space.main(dir) == AvailableSpace::MinContent {
                AvailableSpace::MinContent
            } else {
                AvailableSpace::MaxContent
            };
            let space = Size::MAX_CONTENT.with_main(dir, main_space).with_cross(dir, cross_space);
            measure_main(tree, child.node, known, parent_size, space, dir)
        });
        let padding_main = child.style.padding.main_axis_sum(dir);
        let border_main = child.style.border.main_axis_sum(dir);
        let padding_border_sum = padding_main + border_main;
        child.flex_basis = flex_basis.max(padding_border_sum);
        child.inner_flex_basis = child.flex_basis - padding_main - border_main;
        let edges_main = (child.style.padding + child.style.border).main_axis_sum(dir);

        let min_main = child.min_size.main(dir);
        let max_main = child.max_size.main(dir);
        let is_minimum_moot = child.style.flex_shrink == 0.0
            && child.size.main(dir).is_some_and(|size| size <= child.flex_basis)
            && !is_measuring_every_minimum();
        let clips_main = match IS_ROW {
            true => child.style.overflow.x.is_scroll_container(),
            false => child.style.overflow.y.is_scroll_container(),
        };
        child.minimum_main = match min_main {
            Some(min_main) => min_main,
            None if clips_main => 0.0,
            None if is_minimum_moot => padding_border_sum,
            None => {
                let space = Size::MIN_CONTENT.with_cross(dir, cross_space);
                measure_main(tree, child.node, known, parent_size, space, dir)
                    .maybe_min(child.size.main(dir))
                    .maybe_min(max_main)
                    .max(edges_main)
            }
        };
        let least = child.minimum_main.maybe_max(min_main).max(edges_main);
        child.hypothetical_inner_main = child.flex_basis.maybe_clamp(Some(least), max_main);
        child.hypothetical_outer_main = child.hypothetical_inner_main + child.style.margin.main_axis_sum(dir);
    }
}

/// `flexbox::tree_measure_cross`.
#[inline]
fn measure_cross<Tree: LayoutPartialTree>(
    tree: &mut Tree,
    node: NodeId,
    known: Size<Option<f32>>,
    parent_size: Size<Option<f32>>,
    space: Size<AvailableSpace>,
    dir: FlexDirection,
) -> f32 {
    tree.measure_child_size(node, known, parent_size, space, SizingMode::ContentSize, dir.cross_axis(), Line::FALSE)
}

/// Its counterpart along the main axis.
#[inline]
fn measure_main<Tree: LayoutPartialTree>(
    tree: &mut Tree,
    node: NodeId,
    known: Size<Option<f32>>,
    parent_size: Size<Option<f32>>,
    space: Size<AvailableSpace>,
    dir: FlexDirection,
) -> f32 {
    tree.measure_child_size(node, known, parent_size, space, SizingMode::ContentSize, dir.main_axis(), Line::FALSE)
}

/// `flexbox::determine_container_main_size`.
#[inline]
fn determine_container_main_size<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &mut Tree,
    available_space: Size<AvailableSpace>,
    items: &mut [Item],
    constants: &mut Constants,
) {
    let dir = direction::<IS_ROW>();
    let inset = constants.inset_sum.main(dir);
    let gaps = sum_axis_gaps(constants.gap.main(dir), items.len());
    let outer_main = if let AvailableSpace::Definite(_) = available_space.main(dir) {
        let sum = items
            .iter()
            .map(|child| {
                (child.flex_basis.maybe_max(child.min_size.main(dir)) + child.style.margin.main_axis_sum(dir))
                    .max((child.style.padding + child.style.border).main_axis_sum(dir))
            })
            .sum::<f32>();
        sum + gaps + inset
    } else {
        let mut sum = 0.0;
        for item in items.iter_mut() {
            let size = item.flex_basis + content_contribution::<Tree, IS_ROW>(tree, available_space, item, constants);
            item.outer_target_main = size;
            item.target_main = size;
            sum += size;
        }
        f32_max(0.0, sum + gaps) + inset
    };
    let outer_main =
        outer_main.maybe_clamp(constants.min_size.main(dir), constants.max_size.main(dir)).max(inset);
    constants.container_size.set_main(dir, outer_main);
    constants.inner_container_main = f32_max(outer_main - inset, 0.0);
}

/// What `item`'s content adds to its flex base size in the container's
/// intrinsic main size.
#[inline]
fn content_contribution<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &mut Tree,
    available_space: Size<AvailableSpace>,
    item: &Item,
    constants: &Constants,
) -> f32 {
    let dir = direction::<IS_ROW>();
    let margin_main = item.style.margin.main_axis_sum(dir);
    let style_min = item.min_size.main(dir);
    let style_preferred = item.size.main(dir);
    let style_max = item.max_size.main(dir);
    let basis =
        if IS_ROW { Some(item.flex_basis).maybe_max(style_preferred) } else { Some(item.flex_basis) };
    let basis_min = basis.filter(|_| item.style.flex_shrink == 0.0);
    let basis_max = basis.filter(|_| item.style.flex_grow == 0.0);
    let min_main = style_min.maybe_max(basis_min).or(basis_min).unwrap_or(item.minimum_main).max(item.minimum_main);
    let max_main = style_max.maybe_min(basis_max).or(basis_max).unwrap_or(f32::INFINITY);
    let outer = |inner: f32| {
        let inner = if IS_ROW { inner } else { inner.max(item.flex_basis) };
        (inner + margin_main).maybe_clamp(style_min, style_max)
    };
    let contribution = match (min_main, style_preferred, max_main) {
        (min, Some(preferred), max) if max <= min || max <= preferred => {
            preferred.min(max).max(min) + margin_main
        }
        (min, _, max) if max <= min => min + margin_main,
        _ if item.style.is_scroll_container => item.flex_basis + margin_main,
        (_, Some(preferred), _) => {
            outer(preferred.max(item.style.padding.main_axis_sum(dir) + item.style.border.main_axis_sum(dir)))
        }
        _ => {
            let min_cross = item.min_size.cross(dir);
            let max_cross = item.max_size.cross(dir);
            let cross_parent = constants.node_inner_size.cross(dir);
            let cross_space = available_space
                .cross(dir)
                .map_definite_value(|available| {
                    (cross_parent.unwrap_or(available) - item.style.margin.cross_axis_sum(dir)).max(0.0)
                })
                .maybe_clamp(min_cross, max_cross);
            let mut known = Size::NONE.with_cross(dir, item.size.cross(dir).maybe_clamp(min_cross, max_cross));
            if item.align == AlignItemsKeyword::Stretch && known.cross(dir).is_none() {
                known.set_cross(dir, cross_space.into_option());
            }
            let space = available_space.with_cross(dir, cross_space);
            outer(measure_main(tree, item.node, known, constants.node_inner_size, space, dir))
        }
    };
    let diff = contribution - item.flex_basis;
    if diff > 0.0 {
        let fraction = diff / f32_max(1.0, item.style.flex_grow);
        f32_max(1.0, item.style.flex_grow) * fraction
    } else if diff < 0.0 {
        let scaled_shrink_factor = f32_max(1.0, item.style.flex_shrink) * item.inner_flex_basis;
        let fraction = diff / scaled_shrink_factor;
        if fraction > 0.0 {
            f32_max(1.0, item.style.flex_grow) * fraction
        } else if fraction < 0.0 && scaled_shrink_factor != 0.0 {
            scaled_shrink_factor * fraction
        } else {
            0.0
        }
    } else {
        0.0
    }
}

/// `flexbox::resolve_flexible_lengths`.
#[inline]
fn resolve_flexible_lengths(items: &mut [Item], gap: f32, node_inner_main: Option<f32>, dir: FlexDirection) {
    let gaps = sum_axis_gaps(gap, items.len());
    let hypothetical: f32 = items.iter().map(|child| child.hypothetical_outer_main).sum::<f32>();
    let used_flex_factor = gaps + hypothetical;
    let growing = used_flex_factor < node_inner_main.unwrap_or(0.0);
    let shrinking = used_flex_factor > node_inner_main.unwrap_or(0.0);
    let exactly_sized = !growing & !shrinking;
    let mut unfrozen = 0;
    for child in items.iter_mut() {
        child.target_main = child.hypothetical_inner_main;
        if exactly_sized
            || (child.style.flex_grow == 0.0 && child.style.flex_shrink == 0.0)
            || (growing && child.flex_basis > child.hypothetical_inner_main)
            || (shrinking && child.flex_basis < child.hypothetical_inner_main)
        {
            child.is_frozen = true;
            child.outer_target_main = child.target_main + child.style.margin.main_axis_sum(dir);
        } else {
            unfrozen += 1;
        }
    }
    if exactly_sized || unfrozen == 0 {
        return;
    }
    let used_space = |items: &[Item]| {
        gaps + items
            .iter()
            .map(|child| {
                if child.is_frozen {
                    child.outer_target_main
                } else {
                    child.flex_basis + child.style.margin.main_axis_sum(dir)
                }
            })
            .sum::<f32>()
    };
    let initial_free_space = node_inner_main.maybe_sub(used_space(items)).unwrap_or(0.0);
    while items.iter().any(|child| !child.is_frozen) {
        let used_space = used_space(items);
        let mut sum_flex_grow = 0.0;
        let mut sum_flex_shrink = 0.0;
        for child in items.iter().filter(|child| !child.is_frozen) {
            sum_flex_grow += child.style.flex_grow;
            sum_flex_shrink += child.style.flex_shrink;
        }
        let left = node_inner_main.maybe_sub(used_space);
        let free_space = if growing && sum_flex_grow < 1.0 {
            (initial_free_space * sum_flex_grow - gaps).maybe_min(left)
        } else if shrinking && sum_flex_shrink < 1.0 {
            (initial_free_space * sum_flex_shrink - gaps).maybe_max(left)
        } else {
            left.unwrap_or(used_flex_factor - used_space)
        };
        if free_space.is_normal() {
            if growing && sum_flex_grow > 0.0 {
                for child in items.iter_mut().filter(|child| !child.is_frozen) {
                    child.target_main = child.flex_basis + free_space * (child.style.flex_grow / sum_flex_grow);
                }
            } else if shrinking && sum_flex_shrink > 0.0 {
                let sum_scaled: f32 = items
                    .iter()
                    .filter(|child| !child.is_frozen)
                    .map(|child| child.inner_flex_basis * child.style.flex_shrink)
                    .sum();
                if sum_scaled > 0.0 {
                    for child in items.iter_mut().filter(|child| !child.is_frozen) {
                        let scaled = child.inner_flex_basis * child.style.flex_shrink;
                        child.target_main = child.flex_basis + free_space * (scaled / sum_scaled);
                    }
                }
            }
        }
        let mut total_violation = 0.0;
        for child in items.iter_mut().filter(|child| !child.is_frozen) {
            let clamped =
                child.target_main.maybe_clamp(Some(child.minimum_main), child.max_size.main(dir)).max(0.0);
            let violation = clamped - child.target_main;
            // Held where nothing reads until the item is placed.
            child.offset_main = violation;
            child.target_main = clamped;
            child.outer_target_main = child.target_main + child.style.margin.main_axis_sum(dir);
            total_violation += violation;
        }
        for child in items.iter_mut().filter(|child| !child.is_frozen) {
            child.is_frozen = match total_violation {
                total if total > 0.0 => child.offset_main > 0.0,
                total if total < 0.0 => child.offset_main < 0.0,
                _ => true,
            };
        }
    }
}

/// `flexbox::item_known_dimension_definiteness`.
#[inline(always)]
fn known_definiteness(constants: &Constants, item: &Item, dir: FlexDirection) -> Size<bool> {
    let is_main_definite = constants.has_definite_main || item.is_flex_basis_definite;
    let is_stretched = item.align == AlignItemsKeyword::Stretch && item.is_cross_auto;
    let is_cross_definite = is_stretched
        || item.size.cross(dir).is_some()
        || (!dir.is_row() && constants.is_cross_space_definite);
    Size { width: true, height: true }.with_main(dir, is_main_definite).with_cross(dir, is_cross_definite)
}

/// `flexbox::determine_hypothetical_cross_size`.
#[inline]
fn determine_hypothetical_cross_size<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &mut Tree,
    items: &mut [Item],
    constants: &Constants,
    available_space: Size<AvailableSpace>,
) {
    let dir = direction::<IS_ROW>();
    for child in items.iter_mut() {
        let edges_cross = (child.style.padding + child.style.border).cross_axis_sum(dir);
        let margin_cross = child.style.margin.cross_axis_sum(dir);
        let min_cross = child.min_size.cross(dir);
        let max_cross = child.max_size.cross(dir);
        let child_cross = child.size.cross(dir).maybe_clamp(min_cross, max_cross).maybe_max(edges_cross);
        let child_cross = child_cross.or_else(|| {
            if IS_ROW || child.align == AlignItemsKeyword::Stretch {
                return None;
            }
            let available = constants.node_inner_size.cross(dir).or(match available_space.cross(dir) {
                AvailableSpace::Definite(available) => Some(available),
                _ => None,
            })?;
            let available = (available - margin_cross).max(0.0);
            let known = Size { width: None, height: Some(child.target_main) };
            let parent = constants.node_inner_size;
            let max_content = measure_cross(tree, child.node, known, parent, Size::MAX_CONTENT, dir);
            if max_content <= available {
                return None;
            }
            let min_content = measure_cross(tree, child.node, known, parent, Size::MIN_CONTENT, dir);
            Some(min_content.max(available).maybe_clamp(min_cross, max_cross).max(edges_cross))
        });
        let inner_cross = child_cross.unwrap_or_else(|| {
            let main_space = AvailableSpace::Definite(
                (constants.container_size.main(dir) - child.style.margin.main_axis_sum(dir)).max(0.0),
            );
            let cross_space = available_space
                .cross(dir)
                .map_definite_value(|available| (available - margin_cross).max(0.0))
                .maybe_clamp(min_cross, max_cross)
                .maybe_max(edges_cross);
            tree.compute_child_layout(
                child.node,
                LayoutInput {
                    run_mode: RunMode::ComputeSize,
                    sizing_mode: SizingMode::ContentSize,
                    axis: dir.cross_axis().into(),
                    known_dimensions: Size::NONE.with_main(dir, Some(child.target_main)),
                    known_dimensions_are_definite: known_definiteness(constants, child, dir),
                    parent_size: constants.node_inner_size,
                    available_space: Size::MAX_CONTENT.with_main(dir, main_space).with_cross(dir, cross_space),
                    vertical_margins_are_collapsible: Line::FALSE,
                },
            )
            .size
            .get_abs(dir.cross_axis())
            .maybe_clamp(min_cross, max_cross)
            .max(edges_cross)
        });
        child.hypothetical_inner_cross = inner_cross;
        child.hypothetical_outer_cross = inner_cross + margin_cross;
    }
}

/// `flexbox::calculate_cross_size` and `flexbox::handle_align_content_stretch`.
#[inline]
fn line_cross_size<const IS_ROW: bool>(
    items: &[Item],
    known_dimensions: Size<Option<f32>>,
    constants: &Constants,
) -> f32 {
    let dir = direction::<IS_ROW>();
    let inset = constants.inset_sum.cross(dir);
    let min_cross = constants.min_size.cross(dir);
    let max_cross = constants.max_size.cross(dir);
    let known = known_dimensions.cross(dir);
    let line = if known.is_some() {
        known.maybe_clamp(min_cross, max_cross).maybe_sub(inset).maybe_max(0.0).unwrap_or(0.0)
    } else {
        items
            .iter()
            .fold(0.0, |most: f32, child| most.max(child.hypothetical_outer_cross))
            .maybe_clamp(min_cross.maybe_sub(inset), max_cross.maybe_sub(inset))
    };
    if !constants.stretches_line {
        return line;
    }
    let least = known
        .or(min_cross)
        .maybe_clamp(min_cross, max_cross)
        .maybe_sub(inset)
        .maybe_max(0.0)
        .unwrap_or(0.0);
    if line < least {
        line + (least - line)
    } else {
        line
    }
}

/// `flexbox::distribute_remaining_free_space`.
#[inline]
fn distribute_remaining_free_space(items: &mut [Item], gap: f32, constants: &Constants) {
    let count = items.len();
    let gaps = sum_axis_gaps(gap, count);
    let used_space = gaps + items.iter().map(|child| child.outer_target_main).sum::<f32>();
    let free_space = constants.inner_container_main - used_space;
    let mode = apply_alignment_fallback(free_space, count, constants.justify_content);
    for (index, child) in items.iter_mut().enumerate() {
        child.offset_main = compute_alignment_offset(free_space, count, gap, mode, false, index == 0);
    }
}

/// `flexbox::final_layout_pass`: each child laid out and placed.
#[inline]
fn final_layout_pass<Tree: LayoutPartialTree, const IS_ROW: bool>(
    tree: &mut Tree,
    items: &mut [Item],
    line_cross_size: f32,
    constants: &Constants,
) -> (Rect<f32>, Option<f32>) {
    let dir = direction::<IS_ROW>();
    let mut first_baseline = None;
    let container_size = constants.container_size;
    let border = constants.border;
    let total_offset_cross = constants.content_box_inset.cross_start(dir);
    let mut total_offset_main = constants.content_box_inset.main_start(dir);
    let mut overflow_rect = Rect::ZERO;
    for item in items.iter_mut() {
        let free_cross = line_cross_size - item.outer_target_cross;
        let offset_cross = match item.align {
            AlignItemsKeyword::End | AlignItemsKeyword::FlexEnd => free_cross,
            AlignItemsKeyword::Center => free_cross / 2.0,
            _ => 0.0,
        };
        let mut output = tree.compute_child_layout(
            item.node,
            LayoutInput {
                run_mode: RunMode::PerformLayout,
                sizing_mode: SizingMode::ContentSize,
                axis: RequestedAxis::Both,
                known_dimensions: Size::NONE
                    .with_main(dir, Some(item.target_main))
                    .with_cross(dir, Some(item.target_cross)),
                known_dimensions_are_definite: known_definiteness(constants, item, dir),
                parent_size: constants.node_inner_size,
                available_space: (container_size - item.style.margin.sum_axes())
                    .map(|size| AvailableSpace::Definite(size.max(0.0))),
                vertical_margins_are_collapsible: Line::FALSE,
            },
        );
        let size = output.size;
        let along = total_offset_main + item.offset_main + item.style.margin.main_start(dir);
        let across = total_offset_cross + offset_cross + item.style.margin.cross_start(dir);
        let inner_baseline = output.baselines.first.unwrap_or(size.height);
        let baseline = if IS_ROW {
            across
                + if item.style.overflow.y.is_scroll_container() {
                    inner_baseline.min(size.height).max(0.0)
                } else {
                    inner_baseline
                }
        } else {
            along + inner_baseline
        };
        first_baseline = first_baseline.or(Some(baseline));
        let location = if IS_ROW { Point { x: along, y: across } } else { Point { x: across, y: along } };
        tree.set_unrounded_layout(
            item.node,
            &Layout {
                order: item.order,
                size,
                scrollable_overflow_rect: output.scrollable_overflow_rect,
                scrollbar_size: Size::ZERO,
                location,
                padding: item.style.padding,
                border: item.style.border,
                margin: item.style.margin,
            },
        );
        item.candidates = output.oof_candidates.take();
        if !item.candidates.is_empty() {
            item.candidates.translate(location);
        }
        total_offset_main += item.offset_main + item.style.margin.main_axis_sum(dir) + size.main(dir);

        let from_border = Point { x: location.x - border.left, y: location.y - border.top };
        let mut contribution = compute_scrollable_overflow_contribution(
            from_border,
            size,
            output.scrollable_overflow_rect,
            item.style.overflow,
            Contain::NONE,
            constants.is_scroll_container,
        );
        if contribution != Rect::ZERO {
            contribution.right = f32_max(contribution.right, from_border.x + size.width + item.style.margin.right);
            contribution.bottom = f32_max(contribution.bottom, from_border.y + size.height + item.style.margin.bottom);
        }
        overflow_rect = overflow_rect.union(contribution);
    }
    if constants.is_scroll_container {
        overflow_rect.right += constants.content_box_inset.right - border.right;
        overflow_rect.bottom += constants.content_box_inset.bottom - border.bottom;
    }
    (overflow_rect, first_baseline)
}
