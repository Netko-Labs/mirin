//! mirin: a drawing of the last frame copied into this one.

use super::super::{
    Bounds, DrawOrder, Primitive, PrimitiveKind, ScaledPixels, Scene, SubpixelSprite,
    TransformationMatrix,
    reach::is_pinned,
    sheet::{NONE, Placed, Under},
};
use super::{Extent, Placing};
use std::ops::Range;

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
