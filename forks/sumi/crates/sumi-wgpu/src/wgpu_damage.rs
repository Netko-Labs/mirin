//! mirin: what of a window a frame changes, so only that is painted
//! (upstream paints the whole window each frame).
//!
//! A frame's primitives are compared with the last frame's: where one came,
//! went or differs is damaged. Outside of that the same primitives lie over
//! each other in the same order, so the pixels are the same. The images of a
//! swapchain take turns, so each is painted where any frame since its own
//! last one was damaged (`Images`).

use smallvec::SmallVec;
use std::ops::Range;
use sumi::{
    Bounds, MonochromeSprite, PaintedPath, PolychromeSprite, Quad, ScaledPixels, Shadow,
    SubpixelSprite, Underline,
};

/// Device pixels, `right` and `bottom` outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) left: u32,
    pub(crate) top: u32,
    pub(crate) right: u32,
    pub(crate) bottom: u32,
}

/// Where damaged primitives are, as they say: rounded to pixels once a frame
/// (`Damage::within`), not for each of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Extent {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Extent {
    fn of(bounds: &Bounds<ScaledPixels>) -> Self {
        Self {
            left: bounds.origin.x.0,
            top: bounds.origin.y.0,
            right: bounds.origin.x.0 + bounds.size.width.0,
            bottom: bounds.origin.y.0 + bounds.size.height.0,
        }
    }

    fn intersection(self, other: Self) -> Self {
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

    fn area(&self) -> f32 {
        (self.right - self.left).max(0.0) * (self.bottom - self.top).max(0.0)
    }

    fn shows(&self) -> bool {
        self.left < self.right && self.top < self.bottom && self.right > 0.0 && self.bottom > 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Damage {
    Nothing,
    Within(Extent),
    Whole,
}

impl Damage {
    pub(crate) fn add(&mut self, other: Self) {
        *self = match (*self, other) {
            (Self::Whole, _) | (_, Self::Whole) => Self::Whole,
            (Self::Nothing, damage) | (damage, Self::Nothing) => damage,
            (Self::Within(a), Self::Within(b)) => Self::Within(a.union(b)),
        };
    }

    pub(crate) fn add_drawn(&mut self, drawn: &impl Drawn) {
        let extent = drawn.extent();
        if extent.shows() {
            self.add(Self::Within(extent));
        }
    }

    /// Whether it is most of `extent`, which it then takes in whole.
    fn fills(&mut self, extent: Extent) -> bool {
        let is_most = match self {
            Self::Whole => true,
            Self::Within(damaged) => {
                extent.shows() && damaged.intersection(extent).area() > 0.75 * extent.area()
            }
            Self::Nothing => false,
        };
        if is_most {
            self.add(Self::Within(extent));
        }
        is_most
    }

    /// The pixels to paint in an image of this size: never none (a render
    /// pass has an area), and `None` when it is all of them.
    pub(crate) fn within(self, width: u32, height: u32) -> Option<Area> {
        let area = match self {
            Self::Whole => return None,
            Self::Nothing => Area {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            },
            // With a pixel around for smoothed edges.
            Self::Within(extent) => {
                let left = ((extent.left.floor() - 1.0) as u32).min(width - 1);
                let top = ((extent.top.floor() - 1.0) as u32).min(height - 1);
                Area {
                    left,
                    top,
                    right: ((extent.right.ceil() + 1.0) as u32).clamp(left + 1, width),
                    bottom: ((extent.bottom.ceil() + 1.0) as u32).clamp(top + 1, height),
                }
            }
        };
        let is_whole = area.left == 0 && area.top == 0 && area.right == width;
        (!is_whole || area.bottom != height).then_some(area)
    }
}

/// The images a window's frames take turns in, by handle, each with the
/// damage since it was painted.
#[derive(Default)]
pub(crate) struct Images(SmallVec<[(u64, Damage); 4]>);

impl Images {
    /// What to paint of `image` for a frame that damages `changed`.
    pub(crate) fn take(&mut self, image: u64, changed: Damage) -> Damage {
        let mut repaint = Damage::Whole;
        let mut is_known = false;
        for (known, missed) in &mut self.0 {
            missed.add(changed);
            if *known == image {
                repaint = std::mem::replace(missed, Damage::Nothing);
                is_known = true;
            }
        }
        if !is_known {
            self.0.push((image, Damage::Nothing));
        }
        repaint
    }

    /// The images are gone, or can't be trusted to hold their frame.
    pub(crate) fn forget(&mut self) {
        self.0.clear();
    }
}

/// A primitive the renderer draws.
pub(crate) trait Drawn: Sized {
    /// Where its pixels are.
    fn extent(&self) -> Extent;
    /// What its pixels are in, cheaper to tell.
    fn within(&self) -> Extent {
        self.extent()
    }
    fn is_same(&self, other: &Self) -> bool;

    /// How many the two begin with alike.
    fn count_alike(old: &[Self], new: &[Self]) -> usize {
        let mut pairs = old.iter().zip(new);
        pairs
            .position(|(old, new)| !old.is_same(new))
            .unwrap_or(old.len().min(new.len()))
    }
}

/// Every how many changed primitives it is looked at whether what they are
/// clipped to has changed as a whole.
const MANY: usize = 32;

/// As many primitives as are compared in one go.
const BLOCK: usize = 32;

/// Primitives compared as the bytes the GPU is given.
macro_rules! drawn_from_bytes {
    ($($primitive:ty => |$drawn:ident| $bounds:expr;)*) => {$(
        impl Drawn for $primitive {
            #[inline]
            fn extent(&self) -> Extent {
                let $drawn = self;
                Extent::of(&$bounds).intersection(Extent::of(&self.content_mask.bounds))
            }

            #[inline]
            fn within(&self) -> Extent {
                Extent::of(&self.content_mask.bounds)
            }

            #[inline]
            fn is_same(&self, other: &Self) -> bool {
                bytes_of(std::slice::from_ref(self)) == bytes_of(std::slice::from_ref(other))
            }

            fn count_alike(old: &[Self], new: &[Self]) -> usize {
                let least = old.len().min(new.len());
                let blocks = old[..least].chunks(BLOCK).zip(new[..least].chunks(BLOCK));
                let mut alike = 0;
                for (old, new) in blocks {
                    if bytes_of(old) != bytes_of(new) {
                        let mut pairs = old.iter().zip(new);
                        return alike + pairs.position(|(old, new)| !old.is_same(new)).unwrap_or(0);
                    }
                    alike += old.len();
                }
                least
            }
        }
    )*};
}

drawn_from_bytes! {
    Quad => |quad| quad.bounds;
    Shadow => |shadow| shadow.bounds;
    Underline => |underline| underline.bounds;
    MonochromeSprite => |sprite| sprite.transformation.transform_bounds(sprite.bounds);
    SubpixelSprite => |sprite| sprite.transformation.transform_bounds(sprite.bounds);
    PolychromeSprite => |sprite| sprite.bounds;
}

impl Drawn for PaintedPath {
    fn extent(&self) -> Extent {
        Extent::of(&self.clipped_bounds())
    }

    fn is_same(&self, other: &Self) -> bool {
        self.draws_same(other)
    }
}

/// Primitives as the GPU is given them.
pub(crate) fn bytes_of<T>(primitives: &[T]) -> &[u8] {
    // SAFETY: any initialized memory may be read as bytes. The scene's
    // primitives are `repr(C)` and say their padding as fields.
    unsafe {
        std::slice::from_raw_parts(
            primitives.as_ptr().cast(),
            std::mem::size_of_val(primitives),
        )
    }
}

/// Changed primitives, added to a frame's damage.
///
/// Where most of what a run of them is clipped to has changed (a list that
/// scrolled), all of it is taken as damaged and where each one is no longer
/// asked.
struct Changed<'a> {
    damage: &'a mut Damage,
    count: usize,
    filled: Option<Extent>,
}

impl Changed<'_> {
    #[inline]
    fn add(&mut self, drawn: &impl Drawn) {
        let within = drawn.within();
        if self.filled == Some(within) {
            return;
        }
        self.damage.add_drawn(drawn);
        self.count += 1;
        if self.count.is_multiple_of(MANY) && self.damage.fills(within) {
            self.filled = Some(within);
        }
    }
}

/// Where `new` differs from `old`, in `new`'s indices (empty when nothing
/// does), adding both frames' pixels there to `damage`.
///
/// Of as many primitives the ones at the same index are compared. When some
/// came or went, everything between what the frames begin with and what they
/// end with alike has changed.
pub(crate) fn compare<T: Drawn>(old: &[T], new: &[T], damage: &mut Damage) -> Range<usize> {
    let start = T::count_alike(old, new);
    let mut changed = Changed {
        damage,
        count: 0,
        filled: None,
    };
    if old.len() == new.len() {
        let mut end = start;
        let mut next = start;
        while next < new.len() {
            // Neighbours mostly change together.
            while next < new.len() && !old[next].is_same(&new[next]) {
                changed.add(&old[next]);
                changed.add(&new[next]);
                next += 1;
            }
            end = next;
            next += T::count_alike(&old[next..], &new[next..]);
        }
        return start..end;
    }
    let ends = old[start..].iter().rev().zip(new[start..].iter().rev());
    let alike = ends.take_while(|(old, new)| old.is_same(new)).count();
    for drawn in old[start..old.len() - alike]
        .iter()
        .chain(&new[start..new.len() - alike])
    {
        changed.add(drawn);
    }
    // What follows has moved to other indices.
    start..new.len()
}

#[cfg(test)]
#[path = "wgpu_damage_tests.rs"]
mod tests;
