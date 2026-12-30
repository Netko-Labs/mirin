//! mirin: a scroll, found in two frames: what a content mask holds moved by
//! whole pixels, so the next buffer takes it from the shown one, moved,
//! and only what came into view or changed besides is painted.
//!
//! A pixel is copied only where everything drawn at it now was drawn at
//! where it is copied from, moved with it, or is one colour at both places.
//! Everything else that touches the mask is repainted.

use super::changes::Damage;
use super::region::{Rect, Region};
use crate::wgpu_damage::{Drawn, bytes_of};
use collections::{FxHashMap, FxHashSet};
use sumi::{
    BackgroundKind, Bounds, MonochromeSprite, PaintedPath, PolychromeSprite, Quad, ScaledPixels,
    Shadow, SubpixelSprite, TransformationMatrix, Underline,
};

/// The rows of `rect`, what `mask` shows, moved down by `by` (up where it
/// is negative).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Move {
    pub(super) mask: Bounds<ScaledPixels>,
    pub(super) rect: Rect,
    pub(super) by: i32,
}

impl Move {
    /// Where pixels are copied to: those whose source is inside `rect`.
    pub(super) fn copied(&self) -> Rect {
        self.rect.intersection(self.rect.moved((0, self.by)))
    }
}

/// A primitive that can be told moved down.
pub(super) trait Moves: Drawn + Copy {
    fn mask(&self) -> &Bounds<ScaledPixels>;
    /// It, `by` pixels lower; none where that does not paint the same pixels
    /// moved (a gradient's dither is fixed to the window, a turned sprite
    /// does not move down).
    fn moved(&self, by: i32) -> Option<Self>;
    /// Whether it is one colour all over `rect`.
    fn is_even_over(&self, _rect: Rect) -> bool {
        false
    }
}

fn lower(bounds: &mut Bounds<ScaledPixels>, by: i32) {
    bounds.origin.y.0 += by as f32;
}

impl Moves for Quad {
    fn mask(&self) -> &Bounds<ScaledPixels> {
        &self.content_mask.bounds
    }

    fn moved(&self, by: i32) -> Option<Self> {
        let is_dithered = matches!(
            self.background.kind(),
            BackgroundKind::LinearGradient { .. }
        );
        if is_dithered && by % 4 != 0 {
            return None;
        }
        let mut quad = *self;
        lower(&mut quad.bounds, by);
        Some(quad)
    }

    fn is_even_over(&self, rect: Rect) -> bool {
        let radii = &self.corner_radii;
        let widths = &self.border_widths;
        let is_plain = [
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left,
        ]
        .iter()
        .chain([&widths.top, &widths.right, &widths.bottom, &widths.left])
        .all(|value| value.0 == 0.0);
        is_plain
            && matches!(self.background.kind(), BackgroundKind::Solid(_))
            && Rect::filled(&self.bounds).contains(rect)
            && Rect::filled(self.mask()).contains(rect)
    }
}

impl Moves for Shadow {
    fn mask(&self) -> &Bounds<ScaledPixels> {
        &self.content_mask.bounds
    }

    fn moved(&self, by: i32) -> Option<Self> {
        let mut shadow = *self;
        lower(&mut shadow.bounds, by);
        lower(&mut shadow.shape_bounds, by);
        lower(&mut shadow.caster_bounds, by);
        Some(shadow)
    }
}

macro_rules! moves_down {
    ($($primitive:ty => |$it:ident| $can:expr;)*) => {$(
        impl Moves for $primitive {
            fn mask(&self) -> &Bounds<ScaledPixels> {
                &self.content_mask.bounds
            }

            fn moved(&self, by: i32) -> Option<Self> {
                let $it = self;
                let mut moved = *self;
                lower(&mut moved.bounds, by);
                $can.then_some(moved)
            }
        }
    )*};
}

moves_down! {
    Underline => |_underline| true;
    PolychromeSprite => |_sprite| true;
    MonochromeSprite => |sprite| sprite.transformation == TransformationMatrix::unit();
    SubpixelSprite => |sprite| sprite.transformation == TransformationMatrix::unit();
}

fn mask_key(mask: &Bounds<ScaledPixels>) -> [u32; 4] {
    let (origin, size) = (mask.origin, mask.size);
    [origin.x.0, origin.y.0, size.width.0, size.height.0].map(f32::to_bits)
}

/// The mask most quads moved within, and by how much, when as many moved:
/// a quad is matched with one of the last frame that is the same but for
/// how low it is.
pub(super) fn find(old: &[Quad], new: &[Quad], bounds: Rect) -> Option<Move> {
    const FEWEST: usize = 4;
    let key = |quad: &Quad| {
        let mut quad = *quad;
        quad.bounds.origin.y.0 = 0.0;
        bytes_of(std::slice::from_ref(&quad)).to_vec()
    };
    let mut lows: FxHashMap<Vec<u8>, Vec<f32>> = FxHashMap::default();
    for quad in old {
        lows.entry(key(quad))
            .or_default()
            .push(quad.bounds.origin.y.0);
    }
    let mut votes: FxHashMap<([u32; 4], i32), (usize, Bounds<ScaledPixels>)> = FxHashMap::default();
    for quad in new {
        let Some(found) = lows.get(&key(quad)) else {
            continue;
        };
        for low in found.iter().take(4) {
            let by = quad.bounds.origin.y.0 - low;
            if by != 0.0 && by.fract() == 0.0 && by.abs() < 1e6 {
                let vote = votes.entry((mask_key(quad.mask()), by as i32));
                vote.or_insert((0, *quad.mask())).0 += 1;
            }
        }
    }
    let ((_, by), (count, mask)) = votes.into_iter().max_by_key(|(_, (count, _))| *count)?;
    let rect = Rect::filled(&mask).intersection(bounds);
    (count >= FEWEST && !rect.is_empty()).then_some(Move { mask, rect, by })
}

/// Adds where the move would not copy `old` and `new` right.
pub(super) fn sort<T: Moves>(old: &[T], new: &[T], moving: &Move, damage: &mut Damage) {
    let (mask, rect) = (&moving.mask, moving.rect);
    let copied = moving.copied();
    let shown_to = |extent: Rect| extent.moved((0, moving.by)).intersection(copied);
    fn bytes<T>(primitive: &T) -> &[u8] {
        bytes_of(std::slice::from_ref(primitive))
    }
    let lowered: Vec<T> = old
        .iter()
        .filter(|primitive| primitive.mask() == mask)
        .filter_map(|primitive| primitive.moved(moving.by))
        .collect();
    let drawn_moved: FxHashSet<&[u8]> = lowered.iter().map(bytes).collect();
    let drawn_now: FxHashSet<&[u8]> = new.iter().map(bytes).collect();
    let drawn_before: FxHashSet<&[u8]> = old.iter().map(bytes).collect();
    for primitive in old {
        let is_moved = primitive.mask() == mask
            && primitive
                .moved(moving.by)
                .is_some_and(|moved| drawn_now.contains(bytes(&moved)));
        if is_moved {
            continue;
        }
        let extent = damage.rect_of(primitive.extent());
        if drawn_now.contains(bytes(primitive)) {
            if !extent.intersection(rect).is_empty() && !primitive.is_even_over(rect) {
                damage.add_rect(extent.intersection(copied));
                damage.add_rect(shown_to(extent));
            }
            continue;
        }
        damage.add_rect(extent);
        damage.add_rect(shown_to(extent));
    }
    for primitive in new {
        if !drawn_moved.contains(bytes(primitive)) && !drawn_before.contains(bytes(primitive)) {
            damage.add_rect(damage.rect_of(primitive.extent()));
        }
    }
}

/// Paths are never moved: any that touched the mask is painted again.
pub(super) fn sort_paths(
    old: &[PaintedPath],
    new: &[PaintedPath],
    moving: &Move,
    damage: &mut Damage,
) {
    let copied = moving.copied();
    for path in old.iter().chain(new) {
        let extent = damage.rect_of(path.extent());
        if !extent.intersection(moving.rect).is_empty() {
            damage.add_rect(extent.intersection(copied));
            damage.add_rect(extent.moved((0, moving.by)).intersection(copied));
        }
    }
}

/// What came into view: the part of the mask nothing is copied to.
pub(super) fn uncovered(moving: &Move, region: &mut Region) {
    for rect in moving.rect.minus(moving.copied()) {
        region.add(rect);
    }
}
