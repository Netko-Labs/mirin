//! mirin: what a plain box's style comes to, resolved once.
//!
//! The general algorithms read a style through its compact lengths, for
//! writing directions, sizing keywords, `calc`, aspect ratios, auto margins
//! and more, on every one of the many times a box is measured in a layout.
//! Nearly every box of an app uses none of that. For those,
//! [`PlainStyle::of`] says once what the style is, and `plain_flex` and
//! `plain_block` lay containers of them out with the same arithmetic in the
//! same order, so their results are the general algorithms' to the bit
//! (`tree::taffy_tree::plain_tests`). Anything else goes the general way.

use crate::geometry::{Point, Rect, Size};
use crate::style::{
    AlignContentKeyword, AlignItemsKeyword, AlignmentSafety, BoxSizing, CompactLength, Contain, Dimension, Direction,
    Display, FlexDirection, FlexWrap, LengthPercentageAuto, Overflow, Position, Style, TextAlign,
};
use crate::util::sys::Rc;
use crate::CheapCloneStr;

/// A size a plain box may have.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlainLength {
    /// None of its own.
    Auto,
    /// A length.
    Length(f32),
    /// A fraction of the size around it.
    Percent(f32),
}

impl PlainLength {
    /// `value` as a plain length, or `None` (`calc`, a sizing keyword).
    fn of(value: CompactLength) -> Option<Self> {
        if value.is_auto() {
            Some(Self::Auto)
        } else if value.tag() == CompactLength::LENGTH_TAG {
            Some(Self::Length(value.value()))
        } else if value.tag() == CompactLength::PERCENT_TAG {
            Some(Self::Percent(value.value()))
        } else {
            None
        }
    }

    /// As `MaybeResolve` does.
    #[inline(always)]
    pub(crate) fn resolve(self, around: Option<f32>) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Length(length) => Some(length),
            Self::Percent(fraction) => around.map(|around| around * fraction),
        }
    }

    fn is_percent(self) -> bool {
        matches!(self, Self::Percent(_))
    }
}

/// How a plain box lays its children out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlainContainer {
    /// Not in a plain way.
    None,
    /// A flex row on one line.
    Row,
    /// A flex column on one line.
    Column,
    /// A block.
    Block,
}

/// A plain box's style: in flow, left to right, its size its border box,
/// margins, padding, borders and gaps lengths, its sizes lengths,
/// percentages or none.
#[derive(Debug, Clone, PartialEq)]
pub struct PlainStyle {
    pub(crate) container: PlainContainer,
    pub(crate) size: Size<PlainLength>,
    pub(crate) min_size: Size<PlainLength>,
    pub(crate) max_size: Size<PlainLength>,
    pub(crate) flex_basis: PlainLength,
    pub(crate) flex_grow: f32,
    pub(crate) flex_shrink: f32,
    pub(crate) margin: Rect<f32>,
    pub(crate) padding: Rect<f32>,
    pub(crate) border: Rect<f32>,
    pub(crate) gap: Size<f32>,
    pub(crate) overflow: Point<Overflow>,
    pub(crate) is_scroll_container: bool,
    /// Whether any of its sizes is a percentage.
    pub(crate) has_percent_size: bool,
    pub(crate) is_static: bool,
    /// Whether, a block's child, it shares the block's formatting context.
    pub(crate) is_block: bool,
    /// `Normal` resolved (a flex item's stretches).
    pub(crate) align_items: AlignItemsKeyword,
    pub(crate) align_self: Option<AlignItemsKeyword>,
    pub(crate) justify_content: crate::style::JustifyContent,
    /// Whether its one line stretches to the container's cross size.
    pub(crate) stretches_line: bool,
}

/// `size`, both of its lengths plain.
fn plain_size(size: Size<CompactLength>) -> Option<Size<PlainLength>> {
    Some(Size { width: PlainLength::of(size.width)?, height: PlainLength::of(size.height)? })
}

/// `rect`, all of its edges lengths.
fn plain_rect(rect: Rect<CompactLength>) -> Option<Rect<f32>> {
    let length = |value: CompactLength| (value.tag() == CompactLength::LENGTH_TAG).then(|| value.value());
    Some(Rect {
        left: length(rect.left)?,
        right: length(rect.right)?,
        top: length(rect.top)?,
        bottom: length(rect.bottom)?,
    })
}

/// The alignments the plain solvers know, `Normal` as the `Stretch` it is.
fn plain_alignment(alignment: crate::style::AlignItems) -> Option<AlignItemsKeyword> {
    if alignment.safety == AlignmentSafety::Safe {
        return None;
    }
    match alignment.keyword {
        AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch => Some(AlignItemsKeyword::Stretch),
        AlignItemsKeyword::Baseline | AlignItemsKeyword::SelfStart | AlignItemsKeyword::SelfEnd => None,
        keyword => Some(keyword),
    }
}

impl PlainStyle {
    /// What `style` comes to, or `None` when it is not a plain box's.
    pub fn of<S: CheapCloneStr>(style: &Style<S>) -> Option<Rc<Self>> {
        let is_plain = style.display != Display::None
            && style.direction == Direction::Ltr
            && style.box_sizing == BoxSizing::BorderBox
            && !style.position.is_out_of_flow()
            && style.aspect_ratio.is_none()
            && style.contain == Contain::NONE
            && style.float == crate::style::Float::None
            && style.clear == crate::style::Clear::None
            && !style.item_is_table
            && !style.item_is_replaced
            && !style.item_is_compressible_replaced
            && style.justify_self.is_none()
            && style.inset == Rect { left: AUTO, right: AUTO, top: AUTO, bottom: AUTO }
            && (style.scrollbar_width == 0.0
                || (style.overflow.x != Overflow::Scroll && style.overflow.y != Overflow::Scroll));
        if !is_plain {
            return None;
        }
        let size = plain_size(style.size.map(Dimension::into_raw))?;
        let min_size = plain_size(style.min_size.map(LengthPercentageAuto::into_raw))?;
        let max_size = plain_size(style.max_size.map(LengthPercentageAuto::into_raw))?;
        let flex_basis = PlainLength::of(style.flex_basis.into_raw())?;
        let gap = plain_size(style.gap.map(|gap| gap.into_raw()))?;
        let lengths = [size.width, size.height, min_size.width, min_size.height, max_size.width, max_size.height];
        let is_scroll_container = style.overflow.x.is_scroll_container() || style.overflow.y.is_scroll_container();
        let align_self = match style.align_self {
            Some(alignment) => Some(plain_alignment(alignment)?),
            None => None,
        };
        let align_items = plain_alignment(style.align_items);
        let (gap, has_plain_gap) = match gap {
            Size { width: PlainLength::Length(width), height: PlainLength::Length(height) } => {
                (Size { width, height }, true)
            }
            _ => (Size::ZERO, false),
        };
        let container = match style.display {
            Display::Flex
                if style.flex_wrap == FlexWrap::NoWrap
                    && has_plain_gap
                    && align_items.is_some()
                    && matches!(
                        style.align_content.keyword,
                        AlignContentKeyword::Normal
                            | AlignContentKeyword::Stretch
                            | AlignContentKeyword::Start
                            | AlignContentKeyword::FlexStart
                    ) =>
            {
                match style.flex_direction {
                    FlexDirection::Row => PlainContainer::Row,
                    FlexDirection::Column => PlainContainer::Column,
                    _ => PlainContainer::None,
                }
            }
            Display::Block
                if style.align_content.keyword == AlignContentKeyword::Normal
                    && style.text_align == TextAlign::Auto
                    && matches!(
                        style.justify_items.keyword,
                        AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch
                    ) =>
            {
                PlainContainer::Block
            }
            _ => PlainContainer::None,
        };
        Some(Rc::new(Self {
            container,
            size,
            min_size,
            max_size,
            flex_basis,
            flex_grow: style.flex_grow,
            flex_shrink: style.flex_shrink,
            margin: plain_rect(style.margin.map(LengthPercentageAuto::into_raw))?,
            padding: plain_rect(style.padding.map(|value| value.into_raw()))?,
            border: plain_rect(style.border.map(|value| value.into_raw()))?,
            gap,
            overflow: style.overflow,
            is_scroll_container,
            has_percent_size: flex_basis.is_percent() || lengths.iter().any(|length| length.is_percent()),
            is_static: style.position == Position::Static,
            is_block: style.display == Display::Block && style.align_content.keyword == AlignContentKeyword::Normal,
            align_items: align_items.unwrap_or(AlignItemsKeyword::Stretch),
            align_self,
            justify_content: style.justify_content,
            stretches_line: style.align_content.keyword == AlignContentKeyword::Normal
                || style.align_content == crate::style::AlignContent::STRETCH,
        }))
    }

    /// Its padding and border together, edge by edge.
    #[inline(always)]
    pub(crate) fn padding_border(&self) -> Rect<f32> {
        self.padding + self.border
    }
}

/// An inset not set.
const AUTO: LengthPercentageAuto = LengthPercentageAuto::auto();
