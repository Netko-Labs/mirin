//! mirin: pixels to paint, as a few rectangles.

use crate::wgpu_damage::Extent;
use smallvec::SmallVec;
use sumi::{Bounds, ScaledPixels};

/// More rectangles than this are joined.
const MOST: usize = 8;
/// Pixels that may be painted for nothing to have one rectangle less.
const WASTE: i64 = 2048;

/// Device pixels, `right` and `bottom` outside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[expect(missing_docs)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `f32::ceil` is a call where the target has no SSE4.1.
#[inline]
fn ceil(value: f32) -> i32 {
    let whole = value as i32;
    whole + i32::from((whole as f32) < value)
}

#[inline]
fn floor(value: f32) -> i32 {
    let whole = value as i32;
    whole - i32::from((whole as f32) > value)
}

#[expect(missing_docs)]
impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The pixels whose middles are inside `bounds`: those a GPU fills, once
    /// it has put the corners on its grid of 1/256 pixel (lavapipe's, and
    /// most GPUs'). Every primitive of every rectangle painted comes here,
    /// so it stays in integers: `ceil((round(256 v) - 128) / 256)`.
    #[inline]
    pub(super) fn filled(bounds: &Bounds<ScaledPixels>) -> Self {
        let edge = |value: f32| {
            let steps = (value * 256.0 + 0.5_f32.copysign(value)) as i32;
            ((i64::from(steps) + 127) >> 8) as i32
        };
        let (left, top) = (bounds.origin.x.0, bounds.origin.y.0);
        Self {
            left: edge(left),
            top: edge(top),
            right: edge(left + bounds.size.width.0),
            bottom: edge(top + bounds.size.height.0),
        }
    }

    /// The pixels `extent` touches.
    #[inline]
    pub(super) fn touched(extent: &Extent) -> Self {
        Self {
            left: floor(extent.left),
            top: floor(extent.top),
            right: ceil(extent.right),
            bottom: ceil(extent.bottom),
        }
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub(super) fn area(&self) -> i64 {
        if self.is_empty() {
            return 0;
        }
        i64::from(self.width()) * i64::from(self.height())
    }

    #[inline]
    pub fn intersection(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub(super) fn contains(&self, other: Self) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }

    pub(super) fn moved(self, (x, y): (i32, i32)) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    /// What of it is outside `other`.
    pub fn minus(self, other: Self) -> SmallVec<[Self; 4]> {
        let inside = self.intersection(other);
        if inside.is_empty() {
            return SmallVec::from_slice(&[self]);
        }
        let around = [
            Self::new(self.left, self.top, self.right, inside.top),
            Self::new(self.left, inside.bottom, self.right, self.bottom),
            Self::new(self.left, inside.top, inside.left, inside.bottom),
            Self::new(inside.right, inside.top, self.right, inside.bottom),
        ];
        around.into_iter().filter(|rect| !rect.is_empty()).collect()
    }
}

/// A few rectangles, which may overlap.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    rects: SmallVec<[Rect; MOST]>,
}

#[expect(missing_docs)]
impl Region {
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn clear(&mut self) {
        self.rects.clear();
    }

    pub(super) fn area(&self) -> i64 {
        self.rects.iter().map(Rect::area).sum()
    }

    pub fn add(&mut self, mut rect: Rect) {
        if rect.is_empty() || self.rects.iter().any(|known| known.contains(rect)) {
            return;
        }
        // Joined, it may be worth joining with the ones left.
        while let Some((at, _)) = self.cheapest(rect).filter(|(_, waste)| *waste <= WASTE) {
            rect = rect.union(self.rects.swap_remove(at));
        }
        if self.rects.len() == MOST
            && let Some((at, _)) = self.cheapest(rect)
        {
            let joined = rect.union(self.rects.swap_remove(at));
            return self.add(joined);
        }
        self.rects.push(rect);
    }

    /// The rectangle to join with, and the pixels in neither it brings.
    fn cheapest(&self, rect: Rect) -> Option<(usize, i64)> {
        let waste = |known: &Rect| {
            let both = known.area() + rect.area() - known.intersection(rect).area();
            known.union(rect).area() - both
        };
        let wastes = self.rects.iter().map(waste).enumerate();
        wastes.min_by_key(|(_, waste)| *waste)
    }

    pub fn add_all(&mut self, other: &Self) {
        for rect in &other.rects {
            self.add(*rect);
        }
    }

    /// Only what is inside `rect`.
    pub fn clip(&mut self, rect: Rect) {
        for known in &mut self.rects {
            *known = known.intersection(rect);
        }
        self.rects.retain(|known| !known.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_rectangles_join_and_far_ones_stay_apart() {
        let mut region = Region::default();
        region.add(Rect::new(0, 0, 10, 10));
        region.add(Rect::new(10, 0, 20, 10));
        assert_eq!(region.rects(), [Rect::new(0, 0, 20, 10)]);
        region.add(Rect::new(500, 500, 520, 520));
        assert_eq!(region.rects().len(), 2);
        region.add(Rect::new(2, 2, 4, 4));
        assert_eq!(region.rects().len(), 2);
    }

    #[test]
    fn many_rectangles_are_joined_and_none_is_lost() {
        let mut region = Region::default();
        let all = (0..60).map(|at| {
            Rect::new(
                at * 90 % 1000,
                at * 170 % 700,
                at * 90 % 1000 + 9,
                at * 170 % 700 + 9,
            )
        });
        for rect in all.clone() {
            region.add(rect);
        }
        assert!(region.rects().len() <= MOST);
        for rect in all {
            assert!(region.rects().iter().any(|known| known.contains(rect)));
        }
    }

    #[test]
    fn what_is_left_of_a_rectangle_covers_it_once() {
        let whole = Rect::new(0, 0, 20, 20);
        for hole in [
            Rect::new(5, 5, 9, 9),
            Rect::new(-5, 3, 40, 9),
            Rect::new(30, 0, 40, 5),
        ] {
            let left: i64 = whole.minus(hole).iter().map(Rect::area).sum();
            assert_eq!(left, whole.area() - whole.intersection(hole).area());
        }
    }

    #[test]
    fn a_gpu_fills_the_pixels_whose_middles_are_inside() {
        let bounds = |x: f32, width: f32| Bounds {
            origin: sumi::point(ScaledPixels(x), ScaledPixels(-1.0)),
            size: sumi::size(ScaledPixels(width), ScaledPixels(2.0)),
        };
        assert_eq!(Rect::filled(&bounds(0.4, 2.0)), Rect::new(0, -1, 2, 1));
        assert_eq!(Rect::filled(&bounds(0.6, 2.0)), Rect::new(1, -1, 3, 1));
        assert_eq!(Rect::filled(&bounds(-2.0, 1.0)), Rect::new(-2, -1, -1, 1));
        assert_eq!(Rect::filled(&bounds(0.501, 1.0)), Rect::new(0, -1, 1, 1));
        let everything = Rect::filled(&bounds(-f32::MAX, f32::MAX));
        assert!(everything.left < -1_000_000 && everything.right > -1);
    }
}
