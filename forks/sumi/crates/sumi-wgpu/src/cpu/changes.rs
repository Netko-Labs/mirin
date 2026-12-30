//! mirin: where a frame differs from the last one, as a few rectangles.
//!
//! As `wgpu_damage::compare` does it, but each changed primitive adds its own
//! pixels, so two changes far apart are two small rectangles, not the one
//! that holds both.

use super::atlas::Written;
use super::region::{Rect, Region};
use crate::wgpu_damage::{Drawn, Extent};
use sumi::{
    MonochromeSprite, PaintedPath, PolychromeSprite, Quad, Scene, Shadow, SubpixelSprite, Underline,
};

/// What a frame changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Change {
    #[default]
    Nothing,
    Within(Region),
    Whole,
}

/// The primitives of the last frame painted, kept to compare the next with.
#[derive(Default)]
pub(super) struct Last {
    shadows: Vec<Shadow>,
    quads: Vec<Quad>,
    paths: Vec<PaintedPath>,
    underlines: Vec<Underline>,
    monochrome: Vec<MonochromeSprite>,
    subpixel: Vec<SubpixelSprite>,
    polychrome: Vec<PolychromeSprite>,
    is_known: bool,
}

/// A frame's damage, rounded to whole pixels with one around for smoothed edges.
struct Damage<'a> {
    region: &'a mut Region,
    bounds: Rect,
}

impl Damage<'_> {
    #[inline]
    fn add(&mut self, extent: Extent) {
        if !extent.shows() {
            return;
        }
        let rect = Rect::touched(&extent);
        let rect = Rect::new(rect.left - 1, rect.top - 1, rect.right + 1, rect.bottom + 1);
        self.region.add(rect.intersection(self.bounds));
    }
}

/// Where `new` differs from `old`, as `wgpu_damage::compare` finds it.
fn compare<T: Drawn>(old: &[T], new: &[T], damage: &mut Damage) {
    let start = T::count_alike(old, new);
    if old.len() == new.len() {
        let mut next = start;
        while next < new.len() {
            while next < new.len() && !old[next].is_same(&new[next]) {
                damage.add(old[next].extent());
                damage.add(new[next].extent());
                next += 1;
            }
            next += T::count_alike(&old[next..], &new[next..]);
        }
        return;
    }
    let ends = old[start..].iter().rev().zip(new[start..].iter().rev());
    let alike = ends.take_while(|(old, new)| old.is_same(new)).count();
    let changed = old[start..old.len() - alike]
        .iter()
        .chain(&new[start..new.len() - alike]);
    for drawn in changed {
        damage.add(drawn.extent());
    }
}

/// Sprites whose tiles were written again since the last frame.
fn rewritten<T: Drawn>(
    sprites: &[T],
    tile: impl Fn(&T) -> &sumi::AtlasTile,
    written: &Written,
    damage: &mut Damage,
) {
    for sprite in sprites {
        if written.shows_in(tile(sprite)) {
            damage.add(sprite.extent());
        }
    }
}

impl Last {
    /// What `scene` changes since the last frame, in a window of `bounds`,
    /// keeping it for the next.
    pub(super) fn change(&mut self, scene: &Scene, bounds: Rect, written: &Written) -> Change {
        let change = if self.is_known {
            let mut region = Region::default();
            let mut damage = Damage {
                region: &mut region,
                bounds,
            };
            compare(&self.shadows, &scene.shadows, &mut damage);
            compare(&self.quads, &scene.quads, &mut damage);
            compare(&self.paths, &scene.paths, &mut damage);
            compare(&self.underlines, &scene.underlines, &mut damage);
            compare(&self.monochrome, &scene.monochrome_sprites, &mut damage);
            compare(&self.subpixel, &scene.subpixel_sprites, &mut damage);
            compare(&self.polychrome, &scene.polychrome_sprites, &mut damage);
            if !written.is_empty() {
                let mono = &scene.monochrome_sprites;
                rewritten(mono, |sprite| &sprite.tile, written, &mut damage);
                let poly = &scene.polychrome_sprites;
                rewritten(poly, |sprite| &sprite.tile, written, &mut damage);
            }
            if region.is_empty() {
                Change::Nothing
            } else if region.area() * 10 >= bounds.area() * 9 {
                Change::Whole
            } else {
                Change::Within(region)
            }
        } else {
            Change::Whole
        };
        self.keep(scene);
        change
    }

    fn keep(&mut self, scene: &Scene) {
        fn copy<T: Clone>(into: &mut Vec<T>, from: &[T]) {
            into.clear();
            into.extend_from_slice(from);
        }
        copy(&mut self.shadows, &scene.shadows);
        copy(&mut self.quads, &scene.quads);
        copy(&mut self.paths, &scene.paths);
        copy(&mut self.underlines, &scene.underlines);
        copy(&mut self.monochrome, &scene.monochrome_sprites);
        copy(&mut self.subpixel, &scene.subpixel_sprites);
        copy(&mut self.polychrome, &scene.polychrome_sprites);
        self.is_known = true;
    }

    /// The next frame is compared with nothing: all of it is new.
    pub(super) fn forget(&mut self) {
        self.is_known = false;
    }
}
