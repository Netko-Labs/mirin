//! mirin: a run of visible grid glyphs in one layer has a single mask
//! and paint order. Keep it one operation even on moves which hide some
//! glyphs. Nested retained ranges are offsets in the operation list.

use super::{
    Bounds, DrawOrder, MaskId, MonochromeSprite, PaintOperation, Placing, Primitive, PrimitiveKind,
    ScaledPixels, Scene, SceneReach,
};
use std::sync::Arc;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(crate) struct GlyphRun {
    sprites: Arc<Vec<MonochromeSprite>>,
    all_visible: bool,
    pub(super) bounds: Bounds<ScaledPixels>,
    pub(super) order: DrawOrder,
}

impl PaintOperation {
    // mirin: the parking budget includes a run's backing storage, even
    // after it has moved out of view or only part is currently visible.
    pub(crate) fn parking_cost(&self) -> usize {
        match self {
            Self::Glyphs(run, _) => 1 + run.sprites.capacity(),
            _ => 1,
        }
    }
}

impl GlyphRun {
    fn visible(&self, sprite: &MonochromeSprite) -> bool {
        self.all_visible
            || !sprite
                .bounds
                .intersect(&sprite.content_mask.bounds)
                .is_empty()
    }

    pub(super) fn batch(&self, output: &mut Vec<MonochromeSprite>) {
        let ordered = |sprite: &MonochromeSprite| MonochromeSprite {
            order: self.order,
            ..*sprite
        };
        if self.all_visible {
            output.extend(self.sprites.iter().map(ordered));
        } else {
            output.extend(self.sprites.iter().filter(|s| self.visible(s)).map(ordered));
        }
    }

    fn placed(&self, mask: MaskId, placing: Placing<'_>) -> Self {
        let Some(by) = placing.by else {
            return self.clone();
        };
        let content_mask = *placing.map.cover(mask);
        let mut run = self.clone();
        run.bounds = Bounds::default();
        run.all_visible = true;
        for sprite in Arc::make_mut(&mut run.sprites) {
            sprite.bounds.origin += by;
            sprite.content_mask = content_mask;
            let shown = sprite.bounds.intersect(&content_mask.bounds);
            run.all_visible &= !shown.is_empty();
            run.bounds = run.bounds.join(&shown);
        }
        run
    }

    // A copy may have its own content mask inside the recording.
    // Use the same mask rule as an individual replayed primitive.
    pub(super) fn record_copy(&self, reach: &mut SceneReach) {
        for sprite in self.sprites.iter() {
            reach.take_in(&Primitive::MonochromeSprite(*sprite), None, false);
        }
    }

    pub(super) fn describe(&self, output: &mut Vec<String>) {
        for sprite in self.sprites.iter().filter(|s| self.visible(s)) {
            output.push(
                Primitive::MonochromeSprite(MonochromeSprite {
                    order: self.order,
                    ..*sprite
                })
                .describe(),
            );
        }
    }
}

// An entirely hidden glyph may still belong to the recording.
// Keep those runs on the individual placement path.
fn visible_bounds(sprites: &[MonochromeSprite]) -> Option<Bounds<ScaledPixels>> {
    let first = sprites.first()?;
    let clip = &first.content_mask.bounds;
    let mut bounds = first.bounds.intersect(clip);
    if sprites.len() < 4 || bounds.is_empty() {
        return None;
    }
    for sprite in &sprites[1..] {
        debug_assert_eq!(sprite.content_mask.bounds, *clip);
        let visible = sprite.bounds.intersect(clip);
        if visible.is_empty() {
            return None;
        }
        bounds = bounds.union(&visible);
    }
    Some(bounds)
}

impl Scene {
    pub(crate) fn insert_grid_glyphs(&mut self, sprites: Vec<MonochromeSprite>) {
        if let Some(&id) = self.layer_stack.last()
            && let Some(layer) = self.layers.get_mut(id)
            && let Some(bounds) = visible_bounds(&sprites)
        {
            layer.append(
                self.paint_operations.len(),
                bounds,
                PrimitiveKind::MonochromeSprite,
            );
            if let Some(reach) = &mut self.reach {
                for sprite in &sprites {
                    reach.include(reach.unmasked(sprite.bounds));
                }
            }
            let run = GlyphRun {
                sprites: Arc::new(sprites),
                all_visible: true,
                bounds,
                order: 0,
            };
            self.paint_operations
                .push(PaintOperation::Glyphs(run, self.mask_id));
        } else {
            for sprite in sprites {
                self.insert_primitive(sprite);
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
