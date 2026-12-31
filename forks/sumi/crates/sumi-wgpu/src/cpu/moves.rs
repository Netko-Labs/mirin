//! mirin: a scroll, found in two frames: what a content mask holds moved by
//! whole pixels, so the next buffer takes it from the shown one, moved,
//! and only what came into view or changed besides is painted.
//!
//! A pixel is copied only where everything drawn at it now was drawn at
//! where it is copied from, moved with it, or is one colour at both places.
//! Everything else that touches the mask is repainted.

use super::changes::Damage;
use super::region::{Rect, Region};
use super::seen::{Seen, set_of};
use crate::wgpu_damage::{Drawn, bytes_of};
use collections::{FxHashMap, FxHasher};
use smallvec::SmallVec;
use std::hash::Hasher;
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
    /// It, `by` pixels lower inside the scrolled mask `within`; none where
    /// that does not paint the same pixels moved (a gradient's dither is
    /// fixed to the window, a turned sprite does not move down).
    fn moved(&self, by: i32, within: &Bounds<ScaledPixels>) -> Option<Self>;
    /// Whether it is one colour all over `rect`.
    fn is_even_over(&self, _rect: Rect) -> bool {
        false
    }
}

fn lower(bounds: &mut Bounds<ScaledPixels>, by: i32) {
    bounds.origin.y.0 += by as f32;
}

/// A mask inside the scrolled one (a card's) moves with it, cut by it: where
/// pixels are copied to, that is the mask the copy was drawn in, moved.
fn lower_mask(mask: &mut Bounds<ScaledPixels>, by: i32, within: &Bounds<ScaledPixels>) {
    if mask != within {
        lower(mask, by);
        *mask = mask.intersect(within);
    }
}

impl Moves for Quad {
    fn mask(&self) -> &Bounds<ScaledPixels> {
        &self.content_mask.bounds
    }

    fn moved(&self, by: i32, within: &Bounds<ScaledPixels>) -> Option<Self> {
        let is_dithered = matches!(
            self.background.kind(),
            BackgroundKind::LinearGradient { .. }
        );
        if is_dithered && by % 4 != 0 {
            return None;
        }
        let mut quad = *self;
        lower(&mut quad.bounds, by);
        lower_mask(&mut quad.content_mask.bounds, by, within);
        Some(quad)
    }

    /// Inside its border and away from its round corners, it is its
    /// background, one colour.
    fn is_even_over(&self, rect: Rect) -> bool {
        if !matches!(self.background.kind(), BackgroundKind::Solid(_)) {
            return false;
        }
        let radii = &self.corner_radii;
        let round = [
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left,
        ]
        .iter()
        .fold(0.0_f32, |most, radius| most.max(radius.0))
        .ceil() as i32;
        let widths = &self.border_widths;
        let width = |value: ScaledPixels| value.0.ceil() as i32 + 1;
        let whole = Rect::filled(&self.bounds);
        let inner = Rect::new(
            whole.left + width(widths.left),
            whole.top + width(widths.top),
            whole.right - width(widths.right),
            whole.bottom - width(widths.bottom),
        );
        let across = Rect::new(
            inner.left,
            whole.top + round,
            inner.right,
            whole.bottom - round,
        );
        let down = Rect::new(
            whole.left + round,
            inner.top,
            whole.right - round,
            inner.bottom,
        );
        Rect::filled(self.mask()).contains(rect)
            && (across.intersection(inner).contains(rect)
                || down.intersection(inner).contains(rect))
    }
}

impl Moves for Shadow {
    fn mask(&self) -> &Bounds<ScaledPixels> {
        &self.content_mask.bounds
    }

    fn moved(&self, by: i32, within: &Bounds<ScaledPixels>) -> Option<Self> {
        let mut shadow = *self;
        lower(&mut shadow.bounds, by);
        lower_mask(&mut shadow.content_mask.bounds, by, within);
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

            fn moved(&self, by: i32, within: &Bounds<ScaledPixels>) -> Option<Self> {
                let $it = self;
                let mut moved = *self;
                lower(&mut moved.bounds, by);
                lower_mask(&mut moved.content_mask.bounds, by, within);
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

/// The mask most quads moved within, and by how much: a quad is matched
/// with the nearest of the last frame's that is the same but for how low it
/// is. One that did not move does not count; the winner needs a quarter of
/// the votes, so a frame laid out anew (a filter) is no move.
pub(super) fn find(old: &[Quad], new: &[Quad], bounds: Rect) -> Option<Move> {
    const FEWEST: usize = 4;
    const NEAREST_OF: usize = 64;
    let key = |quad: &Quad| {
        let mut quad = *quad;
        quad.bounds.origin.y.0 = 0.0;
        let mut hasher = FxHasher::default();
        hasher.write(bytes_of(std::slice::from_ref(&quad)));
        hasher.finish()
    };
    let mut lows: FxHashMap<u64, SmallVec<[f32; 2]>> = FxHashMap::default();
    for quad in old {
        lows.entry(key(quad))
            .or_default()
            .push(quad.bounds.origin.y.0);
    }
    let mut votes: FxHashMap<([u32; 4], i32), (usize, Bounds<ScaledPixels>)> = FxHashMap::default();
    let mut voted = 0;
    for quad in new {
        let Some(found) = lows.get(&key(quad)) else {
            continue;
        };
        let low = quad.bounds.origin.y.0;
        let nearest = found.iter().take(NEAREST_OF).map(|old| low - old);
        let Some(by) = nearest.min_by(|a, b| a.abs().total_cmp(&b.abs())) else {
            continue;
        };
        if by != 0.0 && by.fract() == 0.0 && by.abs() < 1e6 {
            let vote = votes.entry((mask_key(quad.mask()), by as i32));
            vote.or_insert((0, *quad.mask())).0 += 1;
            voted += 1;
        }
    }
    let ((_, by), (count, mask)) = votes.into_iter().max_by_key(|(_, (count, _))| *count)?;
    let rect = Rect::filled(&mask).intersection(bounds);
    (count >= FEWEST && count * 4 >= voted && !rect.is_empty()).then_some(Move { mask, rect, by })
}

fn is_inside(mask: &Bounds<ScaledPixels>, within: &Bounds<ScaledPixels>) -> bool {
    let (inner, outer) = (mask.bottom_right(), within.bottom_right());
    mask.origin.x >= within.origin.x
        && mask.origin.y >= within.origin.y
        && inner.x <= outer.x
        && inner.y <= outer.y
}

/// Adds where the move would not copy `old` and `new` right.
pub(super) fn sort<T: Moves>(old: &[T], new: &[T], moving: &Move, damage: &mut Damage) {
    let (mask, rect) = (&moving.mask, moving.rect);
    let copied = moving.copied();
    let shown_to = |extent: Rect| extent.moved((0, moving.by)).intersection(copied);
    let lowered: Vec<Option<T>> = old
        .iter()
        .map(|primitive| {
            is_inside(primitive.mask(), mask)
                .then(|| primitive.moved(moving.by, mask))
                .flatten()
        })
        .collect();
    let seen_moved: Vec<Option<Seen>> = lowered
        .iter()
        .map(|moved| moved.as_ref().map(Seen::of))
        .collect();
    let seen_old: Vec<Seen> = old.iter().map(Seen::of).collect();
    let seen_new: Vec<Seen> = new.iter().map(Seen::of).collect();
    let drawn_moved = set_of(seen_moved.iter().flatten().copied(), old.len());
    let drawn_now = set_of(seen_new.iter().copied(), new.len());
    let drawn_before = set_of(seen_old.iter().copied(), old.len());
    for ((primitive, moved), before) in old.iter().zip(&seen_moved).zip(&seen_old) {
        if moved.is_some_and(|moved| drawn_now.contains(&moved)) {
            continue;
        }
        let extent = damage.rect_of(primitive.extent());
        if drawn_now.contains(before) {
            if !extent.intersection(rect).is_empty() && !primitive.is_even_over(rect) {
                damage.add_rect(extent.intersection(copied));
                damage.add_rect(shown_to(extent));
            }
            continue;
        }
        damage.add_rect(extent);
        damage.add_rect(shown_to(extent));
    }
    for (primitive, now) in new.iter().zip(&seen_new) {
        if !drawn_moved.contains(now) && !drawn_before.contains(now) {
            let extent = damage.rect_of(primitive.extent());
            damage.add_rect(extent);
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
