//! mirin: where a frame differs from the last one, as a few rectangles.
//!
//! As `wgpu_damage::compare` does it, but each changed primitive adds its own
//! pixels, so two changes far apart are two small rectangles, not the one
//! that holds both.

use super::atlas::Written;
use super::moves::{self, Move};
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

impl Change {
    /// `region` in a window of `bounds`: all of it once that is nine tenths.
    fn of(region: Region, bounds: Rect) -> Self {
        if region.is_empty() {
            Change::Nothing
        } else if region.area() * 10 >= bounds.area() * 9 {
            Change::Whole
        } else {
            Change::Within(region)
        }
    }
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
pub(super) struct Damage<'a> {
    region: &'a mut Region,
    bounds: Rect,
}

impl Damage<'_> {
    #[inline]
    fn add(&mut self, extent: Extent) {
        let rect = self.rect_of(extent);
        self.add_rect(rect);
    }

    /// The pixels `extent` may change.
    #[inline]
    pub(super) fn rect_of(&self, extent: Extent) -> Rect {
        if !extent.shows() {
            return Rect::default();
        }
        let rect = Rect::touched(&extent);
        Rect::new(rect.left - 1, rect.top - 1, rect.right + 1, rect.bottom + 1)
            .intersection(self.bounds)
    }

    #[inline]
    pub(super) fn add_rect(&mut self, rect: Rect) {
        if !rect.is_empty() {
            self.region.add(rect.intersection(self.bounds));
        }
    }
}

/// What a frame changes: everywhere, for buffers that will be painted from
/// nothing, and what is left to paint where the shown buffer is copied with
/// `moved` applied.
#[derive(Default)]
pub(super) struct Frame {
    pub(super) change: Change,
    pub(super) painted: Change,
    pub(super) moved: Option<Move>,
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
    pub(super) fn change(&mut self, scene: &Scene, bounds: Rect, written: &Written) -> Frame {
        let frame = if self.is_known {
            let mut region = Region::default();
            self.compare(
                scene,
                &mut Damage {
                    region: &mut region,
                    bounds,
                },
                written,
            );
            let moved = (region.area() * 8 >= bounds.area())
                .then(|| moves::find(&self.quads, &scene.quads, bounds))
                .flatten()
                .and_then(|moving| self.moved(scene, bounds, written, moving, region.area()));
            match moved {
                Some((moving, painted)) => {
                    let mut change = painted.clone();
                    change.add(moving.rect);
                    Frame {
                        change: Change::of(change, bounds),
                        painted: Change::Within(painted),
                        moved: Some(moving),
                    }
                }
                None => {
                    let change = Change::of(region, bounds);
                    Frame {
                        painted: change.clone(),
                        change,
                        moved: None,
                    }
                }
            }
        } else {
            Frame {
                change: Change::Whole,
                painted: Change::Whole,
                moved: None,
            }
        };
        self.keep(scene);
        frame
    }

    fn compare(&self, scene: &Scene, damage: &mut Damage, written: &Written) {
        compare(&self.shadows, &scene.shadows, damage);
        compare(&self.quads, &scene.quads, damage);
        compare(&self.paths, &scene.paths, damage);
        compare(&self.underlines, &scene.underlines, damage);
        compare(&self.monochrome, &scene.monochrome_sprites, damage);
        compare(&self.subpixel, &scene.subpixel_sprites, damage);
        compare(&self.polychrome, &scene.polychrome_sprites, damage);
        if !written.is_empty() {
            rewritten(
                &scene.monochrome_sprites,
                |sprite| &sprite.tile,
                written,
                damage,
            );
            rewritten(
                &scene.polychrome_sprites,
                |sprite| &sprite.tile,
                written,
                damage,
            );
        }
    }

    /// What is left to paint with `moving`, if that is less than `without`.
    fn moved(
        &self,
        scene: &Scene,
        bounds: Rect,
        written: &Written,
        moving: Move,
        without: i64,
    ) -> Option<(Move, Region)> {
        let mut region = Region::default();
        let damage = &mut Damage {
            region: &mut region,
            bounds,
        };
        moves::sort(&self.shadows, &scene.shadows, &moving, damage);
        moves::sort(&self.quads, &scene.quads, &moving, damage);
        compare(&self.paths, &scene.paths, damage);
        moves::sort_paths(&self.paths, &scene.paths, &moving, damage);
        moves::sort(&self.underlines, &scene.underlines, &moving, damage);
        moves::sort(&self.monochrome, &scene.monochrome_sprites, &moving, damage);
        moves::sort(&self.subpixel, &scene.subpixel_sprites, &moving, damage);
        moves::sort(&self.polychrome, &scene.polychrome_sprites, &moving, damage);
        if !written.is_empty() {
            rewritten(
                &scene.monochrome_sprites,
                |sprite| &sprite.tile,
                written,
                damage,
            );
            rewritten(
                &scene.polychrome_sprites,
                |sprite| &sprite.tile,
                written,
                damage,
            );
        }
        moves::uncovered(&moving, &mut region);
        (region.area() < without).then_some((moving, region))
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
