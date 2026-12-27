//! mirin: what shows of a piece, written into the lists the renderer reads.

use super::super::{
    Bounds, ContentMask, DrawOrder, MonochromeSprite, Point, ScaledPixels, Scene, SpriteAnimation,
    SpriteAnimationId,
    sheet::{Item, NONE, Placed, Run, Sheet, Under},
};
use super::{Masks, Piece};

/// How the primitives of a piece are written out.
pub(in crate::scene) struct Writing<'a> {
    by: Option<Point<ScaledPixels>>,
    raise: DrawOrder,
    masks: Masks,
    covers: &'a [ContentMask<ScaledPixels>],
    strips: &'a [Bounds<ScaledPixels>],
    /// Moved, and every one of its primitives shows. One that did not move
    /// keeps the mask it has, which may be less than the piece's.
    shows_all: bool,
}

impl Writing<'_> {
    pub(in crate::scene) fn clip(
        &self,
        under: &Under,
        by: Point<ScaledPixels>,
    ) -> ContentMask<ScaledPixels> {
        let mut clip = self.covers[self.masks.id(under.mask) as usize];
        if under.strip != NONE {
            let strip = self.strips[under.strip as usize] + by;
            clip.bounds = clip.bounds.intersect(&strip);
        }
        clip
    }

    /// An item as it is written, should it show.
    pub(in crate::scene) fn written<T: Placed>(&self, item: &Item<T>) -> T {
        let mut primitive = item.primitive.clone();
        let order = primitive.order_mut();
        *order = order.wrapping_add(self.raise);
        if let Some(by) = self.by {
            primitive.place(by, self.clip(&item.under, by));
        }
        primitive
    }

    fn items<T: Placed>(&self, items: &[Item<T>], output: &mut Vec<T>) {
        if items.is_empty() {
            return;
        }
        // Most of what a scroll copies: nothing to clip or to leave out.
        if let Some(by) = self.by
            && self.shows_all
        {
            let around = self.covers[self.masks.outer as usize];
            output.extend(items.iter().map(|item| {
                let mut primitive = item.primitive.clone();
                let order = primitive.order_mut();
                *order = order.wrapping_add(self.raise);
                let mut clip = around;
                if item.under.strip != NONE {
                    let strip = self.strips[item.under.strip as usize] + by;
                    clip.bounds = clip.bounds.intersect(&strip);
                }
                primitive.place(by, clip);
                primitive
            }));
            return;
        }
        output.reserve(items.len());
        for item in items {
            let primitive = self.written(item);
            if !primitive.shown().is_empty() {
                output.push(primitive);
            }
        }
    }

    fn runs(
        &self,
        runs: &[Run],
        sheet: &Sheet,
        output: &mut Vec<MonochromeSprite>,
        animations: &mut Vec<SpriteAnimation>,
    ) {
        let around = self.covers[self.masks.outer as usize];
        for run in runs {
            let clip = match self.by {
                Some(_) if self.shows_all && run.under.strip == NONE => around,
                Some(by) => self.clip(&run.under, by),
                None => run.clip,
            };
            let order = run.order.wrapping_add(self.raise);
            if run.sprite != NONE {
                let mut sprite = sheet.sprites[run.sprite as usize];
                sprite.order = order;
                if let Some(by) = self.by {
                    sprite.place(by, clip);
                }
                if sprite.shown().is_empty() {
                    continue;
                }
                // An animation's id is its place in its scene.
                if let Some(animation) = sheet.animation(&sprite, run.under.op) {
                    sprite.animation = SpriteAnimationId(animations.len() as u32);
                    animations.push(*animation);
                }
                output.push(sprite);
                continue;
            }
            let by = self.by.unwrap_or_default();
            run.write(sheet, by, clip, order, self.shows_all, output);
        }
    }
}

impl Run {
    /// Its glyphs that show in `clip`, `by` from where they were drawn.
    pub(in crate::scene) fn write(
        &self,
        sheet: &Sheet,
        by: Point<ScaledPixels>,
        clip: ContentMask<ScaledPixels>,
        order: DrawOrder,
        shows_all: bool,
        output: &mut Vec<MonochromeSprite>,
    ) {
        let glyphs = &sheet.glyphs[self.glyphs.start as usize..self.glyphs.end as usize];
        let place = |sprite: &mut MonochromeSprite| {
            sprite.order = order;
            sprite.bounds.origin += by;
            sprite.content_mask = clip;
        };
        if shows_all || holds(&clip.bounds, &(self.full + by)) {
            let start = output.len();
            output.extend_from_slice(glyphs);
            output[start..].iter_mut().for_each(place);
        } else {
            output.extend(glyphs.iter().filter_map(|glyph| {
                let mut sprite = *glyph;
                place(&mut sprite);
                (!sprite.shown().is_empty()).then_some(sprite)
            }));
        }
    }
}

impl Piece {
    pub(in crate::scene) fn writing<'a>(
        &self,
        sheet: &'a Sheet,
        covers: &'a [ContentMask<ScaledPixels>],
    ) -> Writing<'a> {
        Writing {
            by: self.by,
            raise: self.raise,
            masks: self.masks,
            covers,
            strips: &sheet.strips,
            shows_all: false,
        }
    }
}

fn holds(outer: &Bounds<ScaledPixels>, inner: &Bounds<ScaledPixels>) -> bool {
    outer.origin.x <= inner.origin.x
        && outer.origin.y <= inner.origin.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

impl Scene {
    /// Writes what shows of a piece into the lists the renderer reads.
    pub(super) fn write_piece(&mut self, at: usize) {
        let piece = &self.pieces[at];
        let Some(extent) = &piece.extent else { return };
        if piece.shown(extent, &self.covers).is_empty() {
            return;
        }
        let sheet = &self.sheets[piece.sheet as usize];
        let reach = extent.bounds + piece.by.unwrap_or_default();
        let around = &self.covers[piece.masks.outer as usize].bounds;
        let writing = Writing {
            shows_all: piece.by.is_some() && extent.is_plain && holds(around, &reach),
            ..piece.writing(sheet, &self.covers)
        };
        let range = |at: usize| piece.lists[at].start as usize..piece.lists[at].end as usize;
        writing.items(&sheet.shadows[range(0)], &mut self.shadows);
        writing.items(&sheet.quads[range(1)], &mut self.quads);
        writing.items(&sheet.paths[range(2)], &mut self.paths);
        writing.items(&sheet.underlines[range(3)], &mut self.underlines);
        writing.runs(
            &sheet.runs[range(4)],
            sheet,
            &mut self.monochrome_sprites,
            &mut self.animations,
        );
        writing.items(
            &sheet.subpixel_sprites[range(5)],
            &mut self.subpixel_sprites,
        );
        writing.items(
            &sheet.polychrome_sprites[range(6)],
            &mut self.polychrome_sprites,
        );
        writing.items(&sheet.surfaces[range(7)], &mut self.surfaces);
    }
}
