//! mirin: fixed-cell text shares a clip and opacity within a run.
//! Keep the raster key and the drawing of clipped and missing glyphs the
//! same as Window::paint_glyph. An emoji uses its own placement rules.

use super::{PlacedGlyphX, Window};
use crate::{
    Bounds, FontId, GlyphId, Hsla, MonochromeSprite, Pixels, Point, RenderGlyphParams,
    SUBPIXEL_VARIANTS_X, SUBPIXEL_VARIANTS_Y, ScaledPixels, point, util::round_half_toward_zero,
};
use sumi_util::ResultExt;

impl Window {
    #[inline]
    pub(super) fn grid_glyph_x(&self, x: ScaledPixels) -> PlacedGlyphX {
        let variants = SUBPIXEL_VARIANTS_X as f32;
        self.retained_round_half(0, x.0 * variants, variants);
        let quantized = round_half_toward_zero(x.0 * variants) / variants;
        PlacedGlyphX {
            pixel: ScaledPixels(quantized.trunc()),
            variant: (quantized.fract() * variants) as u8,
        }
    }

    /// Paint a run of fixed-cell glyphs in order, skipping missing rasters.
    /// Each item gives origin, face, glyph, foreground and whether it is emoji.
    #[doc(hidden)]
    pub fn paint_grid_run(
        &mut self,
        font_size: Pixels,
        glyphs: impl ExactSizeIterator<Item = (Point<Pixels>, FontId, GlyphId, Hsla, bool)>,
    ) {
        self.invalidator.debug_assert_paint();
        let scale_factor = self.scale_factor();
        let opacity = self.element_opacity();
        let single = self.platform_window.is_subpixel_rendering_supported()
            || SUBPIXEL_VARIANTS_Y != 1
            || glyphs.len() < 4;
        let mut sprites = Vec::new();
        if !single {
            // Do not allocate one sprite for every space or emoji in a
            // large row. Grow with the actual number of visible rasters.
            sprites.reserve(glyphs.len().min(256));
        }
        let mut clip = None;
        let mut baseline = None;
        for (at, font_id, glyph_id, color, emoji) in glyphs {
            if emoji {
                self.next_frame
                    .scene
                    .insert_grid_glyphs(std::mem::take(&mut sprites));
                self.paint_emoji(at, font_id, glyph_id, font_size).log_err();
                continue;
            }
            if single {
                self.paint_glyph(at, font_id, glyph_id, font_size, color)
                    .log_err();
                continue;
            }

            let origin = at.scale(scale_factor);
            let x = self.grid_glyph_x(origin.x);
            // Repeating the same vertical position adds nothing to a
            // retained recording. A combining mark can move off the line.
            let y = match baseline {
                Some((last, pixel)) if last == origin.y => pixel,
                _ => {
                    self.retained_round_half(1, origin.y.0, 1.);
                    let pixel = ScaledPixels(round_half_toward_zero(origin.y.0));
                    baseline = Some((origin.y, pixel));
                    pixel
                }
            };
            let dilation = self.glyph_tiles.dilation(color, |color| {
                self.text_system.glyph_dilation_for_color(color)
            });
            let params = RenderGlyphParams {
                font_id,
                glyph_id,
                font_size,
                subpixel_variant: point(x.variant, 0),
                scale_factor,
                is_emoji: false,
                subpixel_rendering: false,
                dilation,
            };
            if let Some((offset, tile)) = self.glyph_tile(params).log_err().flatten() {
                let bounds = Bounds {
                    origin: point(x.pixel, y) + offset.map(Into::into),
                    size: tile.bounds.size.map(Into::into),
                };
                let mask = *clip.get_or_insert_with(|| self.snapped_content_mask());
                sprites.push(MonochromeSprite::glyph(
                    bounds,
                    mask,
                    tile,
                    color.opacity(opacity),
                    x.variant,
                ));
            }
        }
        self.next_frame.scene.insert_grid_glyphs(sprites);
    }
}
