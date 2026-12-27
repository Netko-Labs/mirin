//! mirin: a run of visible grid glyphs in one layer has a single mask
//! and paint order. Keep it one operation even on moves which hide some
//! glyphs. Nested retained ranges are offsets in the operation list.

use super::{
    Bounds, DrawOrder, MaskId, MonochromeSprite, PaintOperation, Placing, Primitive, PrimitiveKind,
    ScaledPixels, Scene, SceneReach,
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
    fn sprite(&self, clip: ContentMask<ScaledPixels>, order: DrawOrder) -> MonochromeSprite {
        MonochromeSprite {
            order,
            ..MonochromeSprite::glyph(self.bounds, clip, self.tile, self.color, self.variant)
        }
    }
}

#[derive(Clone)]
pub(crate) struct GlyphRun {
    glyphs: Arc<Vec<GridGlyph>>,
    clip: ContentMask<ScaledPixels>,
    all_visible: bool,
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
        self.all_visible || !glyph.bounds.intersect(&self.clip.bounds).is_empty()
    }

    pub(super) fn batch(&self, output: &mut Vec<MonochromeSprite>) {
        let ordered = |glyph: &GridGlyph| glyph.sprite(self.clip, self.order);
        if self.all_visible {
            output.extend(self.glyphs.iter().map(ordered));
        } else {
            output.extend(self.glyphs.iter().filter(|s| self.visible(s)).map(ordered));
        }
    }

    /// Call `pair` with each glyph that shows and the one of `new` in its
    /// place; whether any changed. `None`: the runs do not match.
    pub(super) fn pair(
        &self,
        new: &Self,
        mut pair: impl FnMut(&MonochromeSprite, &MonochromeSprite) -> Option<bool>,
    ) -> Option<bool> {
        if self.glyphs.len() != new.glyphs.len() || self.clip != new.clip {
            return None;
        }
        let mut changed = false;
        for (old, new) in self.glyphs.iter().zip(new.glyphs.iter()) {
            changed |= pair(
                &old.sprite(self.clip, self.order),
                &new.sprite(self.clip, self.order),
            )?;
        }
        Some(changed)
    }

    fn placed(&self, mask: MaskId, placing: Placing<'_>) -> Self {
        let Some(by) = placing.by else {
            return self.clone();
        };
        let content_mask = *placing.map.cover(mask);
        let mut run = self.clone();
        run.bounds = Bounds::default();
        run.clip = content_mask;
        run.all_visible = true;
        for glyph in Arc::make_mut(&mut run.glyphs) {
            glyph.bounds.origin += by;
            let shown = glyph.bounds.intersect(&content_mask.bounds);
            run.all_visible &= !shown.is_empty();
            run.bounds = run.bounds.join(&shown);
        }
        run
    }

    // A copy may have its own content mask inside the recording.
    // Use the same mask rule as an individual replayed primitive.
    pub(super) fn record_copy(&self, reach: &mut SceneReach) {
        for glyph in self.glyphs.iter() {
            reach.take_in(
                &Primitive::MonochromeSprite(glyph.sprite(self.clip, self.order)),
                None,
                false,
            );
        }
    }

    pub(super) fn describe(&self, output: &mut Vec<String>) {
        for glyph in self.glyphs.iter().filter(|s| self.visible(s)) {
            output
                .push(Primitive::MonochromeSprite(glyph.sprite(self.clip, self.order)).describe());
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
                clip,
                all_visible: true,
                bounds,
                order: 0,
            };
            self.paint_operations
                .push(PaintOperation::Glyphs(run, self.mask_id));
        } else {
            for glyph in glyphs {
                self.insert_primitive(glyph.sprite(clip, 0));
            }
        }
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
