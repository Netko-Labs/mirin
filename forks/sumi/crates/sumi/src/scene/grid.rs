//! mirin: a run of visible glyphs in one layer (a row of a cell grid, a line
//! of text) has a single mask and paint order. Keep it one operation even on
//! moves which hide some glyphs. Nested retained ranges are offsets in the
//! operation list. A run moved shares its glyphs with the one it was copied
//! from and says how far it moved, so a scroll touches them only to write
//! the sprites.

use super::{
    Bounds, DrawOrder, MaskId, MonochromeSprite, PaintOperation, Placing, Point, Primitive,
    PrimitiveKind, ScaledPixels, Scene, SceneReach,
};
use crate::{AtlasTile, ContentMask, Hsla};
use std::sync::Arc;

#[cfg(test)]
mod tests;

// mirin: keep the mask on the run. The transform is always the identity.
// Expand to the platform's sprite layout once when adding the batch.
#[derive(Clone, Copy)]
pub(crate) struct GridGlyph {
    pub(crate) bounds: Bounds<ScaledPixels>,
    pub(crate) tile: AtlasTile,
    pub(crate) color: Hsla,
    pub(crate) variant: u8,
}

impl GridGlyph {
    #[inline]
    fn sprite(&self, run: &GlyphRun) -> MonochromeSprite {
        let bounds = self.bounds + run.by;
        MonochromeSprite {
            order: run.order,
            ..MonochromeSprite::glyph(bounds, run.clip, self.tile, self.color, self.variant)
        }
    }
}

#[derive(Clone)]
pub(crate) struct GlyphRun {
    glyphs: Arc<Vec<GridGlyph>>,
    /// How far from where they were drawn the glyphs are (whole device pixels).
    by: Point<ScaledPixels>,
    clip: ContentMask<ScaledPixels>,
    all_visible: bool,
    /// How far the glyphs reach, shown or not.
    full: Bounds<ScaledPixels>,
    /// How far what shows of them does.
    pub(super) bounds: Bounds<ScaledPixels>,
    pub(super) order: DrawOrder,
}

impl PaintOperation {
    // mirin: the parking budget includes a run's backing storage, even
    // after it has moved out of view or only part is currently visible.
    pub(crate) fn parking_cost(&self) -> usize {
        match self {
            Self::Glyphs(run, _) => 1 + run.glyphs.capacity(),
            _ => 1,
        }
    }
}

impl GlyphRun {
    fn visible(&self, glyph: &GridGlyph) -> bool {
        self.all_visible || (glyph.bounds + self.by).intersects(&self.clip.bounds)
    }

    pub(super) fn batch(&self, output: &mut Vec<MonochromeSprite>) {
        let sprite = |glyph: &GridGlyph| glyph.sprite(self);
        if self.all_visible {
            output.extend(self.glyphs.iter().map(sprite));
        } else {
            output.extend(self.glyphs.iter().filter(|s| self.visible(s)).map(sprite));
        }
    }

    pub(super) fn placed(&self, mask: MaskId, placing: Placing<'_>) -> Self {
        let mut run = self.clone();
        let Some(by) = placing.by else {
            return run;
        };
        run.by += by;
        run.full.origin += by;
        run.clip = *placing.map.cover(mask);
        let shown = run.full.intersect(&run.clip.bounds);
        if shown == run.full {
            run.all_visible = true;
            run.bounds = shown;
            return run;
        }
        run.all_visible = true;
        run.bounds = Bounds::default();
        for glyph in run.glyphs.iter() {
            let shown = (glyph.bounds + run.by).intersect(&run.clip.bounds);
            run.all_visible &= !shown.is_empty();
            run.bounds = run.bounds.join(&shown);
        }
        run
    }

    /// What it shows once copied, if all its glyphs did and do: then it can
    /// keep its place among what it was drawn with (`Scene::replay_as_one`).
    pub(super) fn stays_whole(
        &self,
        mask: MaskId,
        placing: Placing<'_>,
    ) -> Option<Bounds<ScaledPixels>> {
        if placing.by.is_none() {
            return (!self.bounds.is_empty()).then_some(self.bounds);
        }
        let placed = self.placed(mask, placing);
        (self.all_visible && placed.all_visible).then_some(placed.bounds)
    }

    // A copy may have its own content mask inside the recording.
    // Use the same mask rule as an individual replayed primitive.
    pub(super) fn record_copy(&self, reach: &mut SceneReach) {
        for glyph in self.glyphs.iter() {
            reach.take_in(
                &Primitive::MonochromeSprite(glyph.sprite(self)),
                None,
                false,
            );
        }
    }

    pub(super) fn describe(&self, output: &mut Vec<String>) {
        for glyph in self.glyphs.iter().filter(|s| self.visible(s)) {
            output.push(Primitive::MonochromeSprite(glyph.sprite(self)).describe());
        }
    }
}

// An entirely hidden glyph may still belong to the recording.
// Keep those runs on the individual placement path. Otherwise return
// the original pixel bounds so the layer and the recording can each clip them.
fn bounds_if_visible(
    glyphs: &[GridGlyph],
    clip: &Bounds<ScaledPixels>,
) -> Option<Bounds<ScaledPixels>> {
    let first = glyphs.first()?;
    if glyphs.len() < 4 || clip.is_empty() {
        return None;
    }
    let mut top_left = first.bounds.origin;
    let mut bottom_right = first.bounds.bottom_right();
    for glyph in glyphs {
        let bounds = &glyph.bounds;
        if bounds.is_empty() || !bounds.intersects(clip) {
            return None;
        }
        top_left = top_left.min(&bounds.origin);
        bottom_right = bottom_right.max(&bounds.bottom_right());
    }
    Some(Bounds::from_corners(top_left, bottom_right))
}

impl Scene {
    pub(crate) fn insert_grid_glyphs(
        &mut self,
        clip: ContentMask<ScaledPixels>,
        glyphs: Vec<GridGlyph>,
    ) {
        if let Some(&id) = self.layer_stack.last()
            && let Some(layer) = self.layers.get_mut(id)
            && let Some(full) = bounds_if_visible(&glyphs, &clip.bounds)
        {
            // Every glyph meets this clip, so clipping their combined bounds
            // gives the same edges as combining the clipped bounds.
            let bounds = full.intersect(&clip.bounds);
            layer.append(
                self.paint_operations.len(),
                bounds,
                PrimitiveKind::MonochromeSprite,
            );
            if let Some(reach) = &mut self.reach {
                // An inner mask is part of the drawing. It may differ
                // from the outer clip and hide individual glyphs.
                if reach.own.is_none_or(|own| own.intersect(&full) == full) {
                    reach.include(full);
                } else {
                    for glyph in &glyphs {
                        reach.include(reach.unmasked(glyph.bounds));
                    }
                }
            }
            let run = GlyphRun {
                glyphs: Arc::new(glyphs),
                by: Point::default(),
                clip,
                all_visible: true,
                full,
                bounds,
                order: 0,
            };
            self.paint_operations
                .push(PaintOperation::Glyphs(run, self.mask_id));
        } else {
            for glyph in glyphs {
                self.insert_primitive(MonochromeSprite::glyph(
                    glyph.bounds,
                    clip,
                    glyph.tile,
                    glyph.color,
                    glyph.variant,
                ));
            }
        }
    }

    /// The glyphs put in the layer just opened, up to its end, are one line's:
    /// those that follow one another make one run.
    pub(crate) fn join_glyphs(&mut self) {
        self.joins_glyphs = true;
    }

    /// A glyph of a line that shows (`clipped` of it), in the open layer.
    /// Whether it began a run of its own.
    pub(super) fn append_to_line(
        &mut self,
        glyph: GridGlyph,
        clip: ContentMask<ScaledPixels>,
        clipped: Bounds<ScaledPixels>,
    ) -> bool {
        if let Some(PaintOperation::Glyphs(run, mask)) = self.paint_operations.last_mut()
            && *mask == self.mask_id
            && run.clip == clip
            && let Some(glyphs) = Arc::get_mut(&mut run.glyphs)
        {
            run.full = run.full.union(&glyph.bounds);
            run.bounds = run.bounds.union(&clipped);
            glyphs.push(glyph);
            return false;
        }
        let full = glyph.bounds;
        let mut glyphs = Vec::with_capacity(16);
        glyphs.push(glyph);
        let run = GlyphRun {
            glyphs: Arc::new(glyphs),
            by: Point::default(),
            clip,
            all_visible: true,
            full,
            bounds: clipped,
            order: 0,
        };
        self.paint_operations
            .push(PaintOperation::Glyphs(run, self.mask_id));
        true
    }

    pub(super) fn replay_grid_glyphs(
        &mut self,
        run: &GlyphRun,
        mask: MaskId,
        placing: Placing<'_>,
    ) {
        let mut run = run.placed(mask, placing);
        if let Some(reach) = &mut self.reach {
            run.record_copy(reach);
        }
        if !run.bounds.is_empty() {
            let kind = PrimitiveKind::MonochromeSprite;
            if let Some(&id) = self.layer_stack.last()
                && let Some(layer) = self.layers.get_mut(id)
            {
                layer.append(self.paint_operations.len(), run.bounds, kind);
            } else {
                run.order = self
                    .primitive_bounds
                    .insert(run.bounds, kind, kind.max_shared_kind());
                run.batch(&mut self.monochrome_sprites);
            }
        }
        self.paint_operations
            .push(PaintOperation::Glyphs(run, placing.map.id(mask)));
    }
}
