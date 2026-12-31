//! mirin: glyphs go into a sheet by runs.

use super::{
    super::{
        AtlasTile, Bounds, ContentMask, Hsla, PrimitiveKind, ScaledPixels, Scene,
        sheet::{GridGlyph, NONE, Run, Under},
    },
    Pending,
};

impl Scene {
    /// A glyph's sprite. Those of a layer drawn one after another under one
    /// mask make one operation.
    pub(crate) fn insert_glyph(
        &mut self,
        bounds: Bounds<ScaledPixels>,
        clip: ContentMask<ScaledPixels>,
        tile: AtlasTile,
        color: Hsla,
        variant: u8,
    ) {
        let shown = bounds.intersect(&clip.bounds);
        let shows = !shown.is_empty();
        let mut reach = shown;
        if let Some(recording) = &mut self.reach {
            let own = recording.include(bounds);
            if !shows && !recording.keeps(own) {
                return;
            }
            reach = own.join(&shown);
        } else if !shows {
            return;
        }
        let at = self.fresh.glyphs.len() as u32;
        let glyph = GridGlyph {
            bounds,
            tile,
            color,
            variant,
        };
        self.fresh.glyphs.push(glyph.sprite());
        let kind = PrimitiveKind::MonochromeSprite;
        let layer = self.layer_stack.last().copied();
        if let Some(layer) = layer {
            self.layers[layer].include(reach, kind);
            if let Some((in_layer, Pending::Run(run))) = self.pending.last_mut()
                && *in_layer as usize == layer
                && run.under.mask == self.mask_id
                && run.under.op + 1 == self.fresh.ops
                && run.clip == clip
            {
                run.under.reach = run.under.reach.union(&reach);
                run.full = run.full.union(&bounds);
                run.glyphs.end = at + 1;
                return;
            }
        }
        let run = Run {
            under: Under {
                op: self.next_op(),
                mask: self.mask_id,
                strip: NONE,
                reach,
            },
            order: 0,
            clip,
            full: bounds,
            glyphs: at..at + 1,
            sprite: NONE,
        };
        if let Some(layer) = layer {
            self.pending.push((layer as u32, Pending::Run(run)));
        } else {
            let order = self
                .primitive_bounds
                .insert(reach, kind, kind.max_shared_kind());
            self.write_run(Run { order, ..run });
        }
    }

    /// The glyphs of a grid's row, in its layer: one operation when each
    /// shows and no mask inside the retained subtree being drawn cuts one.
    pub(crate) fn insert_grid_glyphs(
        &mut self,
        clip: ContentMask<ScaledPixels>,
        glyphs: Vec<GridGlyph>,
    ) {
        let bounds = |glyph: &GridGlyph| glyph.bounds;
        let Some(full) = glyphs.iter().map(bounds).reduce(|a, b| a.union(&b)) else {
            return;
        };
        let own = self.reach.as_ref().and_then(|recording| recording.own);
        let shows = |glyph: &GridGlyph| !glyph.bounds.intersect(&clip.bounds).is_empty();
        let layer = self.layer_stack.last().copied();
        let Some(layer) = layer.filter(|_| {
            own.is_none_or(|own| own.intersect(&full) == full) && glyphs.iter().all(shows)
        }) else {
            for glyph in glyphs {
                self.insert_glyph(glyph.bounds, clip, glyph.tile, glyph.color, glyph.variant);
            }
            return;
        };
        let reach = match &mut self.reach {
            Some(recording) => recording.include(full),
            None => full.intersect(&clip.bounds),
        };
        self.layers[layer].include(reach, PrimitiveKind::MonochromeSprite);
        let start = self.fresh.glyphs.len() as u32;
        let sprites = glyphs.into_iter().map(GridGlyph::sprite);
        self.fresh.glyphs.extend(sprites);
        let run = Run {
            under: Under {
                op: self.next_op(),
                mask: self.mask_id,
                strip: NONE,
                reach,
            },
            order: 0,
            clip,
            full,
            glyphs: start..self.fresh.glyphs.len() as u32,
            sprite: NONE,
        };
        self.pending.push((layer as u32, Pending::Run(run)));
    }
}
