//! mirin: a drawing of the last frame copied into this one.

use super::super::{
    Bounds, ContentMask, DrawOrder, MonochromeSprite, Point, Primitive, PrimitiveKind,
    ScaledPixels, Scene, SpriteAnimation, SpriteAnimationId, SubpixelSprite, TransformationMatrix,
    reach::is_pinned,
    sheet::{Item, NONE, Placed, Run, Sheet, Under},
};
use super::{Extent, Masks, Placing};
use std::ops::Range;

/// How the primitives of a piece are written out.
struct Writing<'a> {
    by: Option<Point<ScaledPixels>>,
    raise: DrawOrder,
    masks: Masks,
    covers: &'a [ContentMask<ScaledPixels>],
    strips: &'a [Bounds<ScaledPixels>],
    /// Every one of its primitives shows.
    shows_all: bool,
}

impl Writing<'_> {
    fn clip(&self, under: &Under, by: Point<ScaledPixels>) -> ContentMask<ScaledPixels> {
        let mut clip = self.covers[self.masks.id(under.mask) as usize];
        if under.strip != NONE {
            let strip = self.strips[under.strip as usize] + by;
            clip.bounds = clip.bounds.intersect(&strip);
        }
        clip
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
            let mut primitive = item.primitive.clone();
            let order = primitive.order_mut();
            *order = order.wrapping_add(self.raise);
            if let Some(by) = self.by {
                primitive.place(by, self.clip(&item.under, by));
            }
            if self.shows_all || !primitive.shown().is_empty() {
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
        let sprites = glyphs.iter().map(|glyph| MonochromeSprite {
            order,
            animation: SpriteAnimationId::glyph_variant(glyph.variant),
            tile: glyph.tile,
            bounds: Bounds {
                origin: glyph.bounds.origin + by,
                size: glyph.bounds.size,
            },
            content_mask: clip,
            color: glyph.color,
            transformation: TransformationMatrix::unit(),
        });
        if shows_all || holds(&clip.bounds, &(self.full + by)) {
            output.extend(sprites);
        } else {
            output.extend(sprites.filter(|sprite| !sprite.shown().is_empty()));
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
    /// Copies a drawing of the finished scene `prev`, where it was or moved.
    /// It goes into the bounds tree once (`BoundsTree::insert_spanning`), as
    /// wide as what shows of it, and its primitives keep their draw orders
    /// among themselves, above whatever was drawn under those bounds; what is
    /// drawn over them later comes after them all. Those orders hold wherever
    /// it is copied: they were given by how far each primitive may show, not
    /// by what showed (`Scene::insert_op`). So is this one's place, inside a
    /// retained subtree being drawn anew: hidden there now, it may show with
    /// what is drawn over it once that subtree is copied.
    pub(crate) fn replay_placed(&mut self, range: Range<usize>, prev: &Scene, placing: Placing) {
        if range.is_empty() {
            return;
        }
        if !self.layer_stack.is_empty() {
            self.replay_in_layer(range, prev, placing);
            return;
        }
        self.close_fresh();
        let first_new = self.pieces.len();
        let first = prev
            .pieces
            .partition_point(|piece| piece.end() <= range.start);
        // What it shows, and the span of its draw orders.
        let mut unit: Option<(Bounds<ScaledPixels>, i32, PrimitiveKind, i32, PrimitiveKind)> = None;
        for piece in &prev.pieces[first..] {
            if piece.start >= range.end {
                break;
            }
            let sheet = &prev.sheets[piece.sheet as usize];
            let mut part = piece.part(sheet, &range, self.len);
            part.sheet = self.take_sheet(&prev.sheets, piece.sheet);
            part.masks = part
                .masks
                .then(&placing.old_masks, placing.new_masks, placing.outer);
            if let Some(by) = placing.by {
                part.by = Some(part.by.unwrap_or_default() + by);
            }
            if part.extent.is_none() {
                part.extent = Extent::of(sheet, &part.lists, &part.masks);
            }
            if let Some(extent) = &part.extent {
                let mut shown = part.shown(extent, &self.covers);
                if let Some(recording) = &self.reach {
                    let full = extent.bounds + part.by.unwrap_or_default();
                    shown = recording.unmasked(full).join(&shown);
                }
                if !shown.is_empty() {
                    let first = extent.first.wrapping_add(part.raise) as i32;
                    let last = extent.last.wrapping_add(part.raise) as i32;
                    unit = Some(match unit {
                        None => (shown, first, extent.share, last, extent.top),
                        Some((bounds, was_first, share, was_last, top)) => (
                            bounds.union(&shown),
                            first.min(was_first),
                            match first.cmp(&was_first) {
                                std::cmp::Ordering::Less => extent.share,
                                std::cmp::Ordering::Equal => share.min(extent.share),
                                std::cmp::Ordering::Greater => share,
                            },
                            last.max(was_last),
                            match last.cmp(&was_last) {
                                std::cmp::Ordering::Greater => extent.top,
                                std::cmp::Ordering::Equal => top.max(extent.top),
                                std::cmp::Ordering::Less => top,
                            },
                        ),
                    });
                }
            }
            self.pieces.push(part);
        }
        self.len += range.len();
        self.fresh_start = self.len;
        if !placing.absorbed && self.reach.is_some() {
            for at in first_new..self.pieces.len() {
                self.take_in_piece(at);
            }
        }
        let Some((bounds, first, share, last, top)) = unit else {
            return;
        };
        let span = last.wrapping_sub(first) as u32;
        let base = self
            .primitive_bounds
            .insert_spanning(bounds, span, top, share);
        for at in first_new..self.pieces.len() {
            let piece = &mut self.pieces[at];
            piece.raise = piece
                .raise
                .wrapping_add(base.wrapping_sub(first as DrawOrder));
            self.write_piece(at);
        }
    }

    /// Writes what shows of a piece into the lists the renderer reads.
    fn write_piece(&mut self, at: usize) {
        let piece = &self.pieces[at];
        let Some(extent) = &piece.extent else { return };
        if piece.shown(extent, &self.covers).is_empty() {
            return;
        }
        let sheet = &self.sheets[piece.sheet as usize];
        let reach = extent.bounds + piece.by.unwrap_or_default();
        let around = &self.covers[piece.masks.outer as usize].bounds;
        let writing = Writing {
            by: piece.by,
            raise: piece.raise,
            masks: piece.masks,
            covers: &self.covers,
            strips: &sheet.strips,
            shows_all: extent.is_plain && holds(around, &reach),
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

    /// `SceneReach::take_in` for each primitive of a piece copied.
    fn take_in_piece(&mut self, at: usize) {
        let Some(recording) = &mut self.reach else {
            return;
        };
        let piece = &self.pieces[at];
        let sheet = &self.sheets[piece.sheet as usize];
        let by = piece.by.unwrap_or_default();
        let mask = |under: &Under| self.covers[piece.masks.id(under.mask) as usize];
        let range = |at: usize| piece.lists[at].start as usize..piece.lists[at].end as usize;
        macro_rules! take_in {
            ($($at:expr => $list:ident, $pinned:expr;)*) => {$(
                for item in &sheet.$list[range($at)] {
                    let mut bounds = item.primitive.bounds() + by;
                    if item.under.strip != NONE {
                        let strip = sheet.strips[item.under.strip as usize] + by;
                        bounds = bounds.intersect(&strip);
                    }
                    let is_pinned: fn(&_) -> bool = $pinned;
                    recording.take_in_copy(bounds, mask(&item.under), is_pinned(&item.primitive));
                }
            )*};
        }
        take_in!(
            0 => shadows, |_| false;
            1 => quads, |_| false;
            2 => paths, |_| true;
            3 => underlines, |_| false;
            5 => subpixel_sprites, |sprite: &SubpixelSprite| sprite.transformation != TransformationMatrix::unit();
            6 => polychrome_sprites, |_| false;
            7 => surfaces, |_| true;
        );
        for run in &sheet.runs[range(4)] {
            let mask = mask(&run.under);
            if run.sprite != NONE {
                let sprite = &sheet.sprites[run.sprite as usize];
                let is_pinned = is_pinned(sprite.animation, &sprite.transformation);
                recording.take_in_copy(sprite.bounds + by, mask, is_pinned);
            }
            for glyph in &sheet.glyphs[run.glyphs.start as usize..run.glyphs.end as usize] {
                recording.take_in_copy(glyph.bounds + by, mask, false);
            }
        }
    }

    /// Copies a drawing into an open layer. No element draws another inside
    /// one (`Window::paint_layer`), so this is only kept right, not quick: it
    /// is drawn anew, a layer in the open one for each of its draw orders.
    fn replay_in_layer(&mut self, range: Range<usize>, prev: &Scene, placing: Placing) {
        let mut copy = Scene::default();
        copy.covers.clone_from(&self.covers);
        copy.replay_placed(range, prev, placing);
        copy.finish();
        let mut drawn: Vec<(DrawOrder, Primitive)> = Vec::new();
        macro_rules! take {
            ($($list:ident => $kind:ident),*) => {$(
                drawn.extend(copy.$list.drain(..).map(|it| (it.order, Primitive::$kind(it))));
            )*};
        }
        take!(
            shadows => Shadow, quads => Quad, paths => Path, underlines => Underline,
            monochrome_sprites => MonochromeSprite, subpixel_sprites => SubpixelSprite,
            polychrome_sprites => PolychromeSprite, surfaces => Surface
        );
        drawn.sort_by_key(|(order, _)| *order);
        let mut open = None;
        for (order, primitive) in drawn {
            if open != Some(order) {
                if open.is_some() {
                    self.pop_layer();
                }
                self.push_layer();
                open = Some(order);
            }
            match primitive {
                Primitive::MonochromeSprite(sprite) => {
                    match copy.animations.get(sprite.animation.0 as usize) {
                        Some(animation) => self.insert_animated_sprite(sprite, *animation),
                        None => self.insert_primitive(sprite),
                    }
                }
                primitive => self.insert_primitive(primitive),
            }
        }
        if open.is_some() {
            self.pop_layer();
        }
    }
}
