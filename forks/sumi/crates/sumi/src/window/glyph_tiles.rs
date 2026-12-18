//! mirin: the atlas and the text system are shared and each takes a lock.
//! Within one draw a repeated glyph can reuse both lookups. Keep only the
//! raster offset and tile, never the position, mask, colour or paint order.

use crate::{AtlasTile, DevicePixels, Point, RenderGlyphParams};
use anyhow::Result;
use collections::FxHashMap;

const MAX_GLYPHS: usize = 512;

type Raster = (Point<DevicePixels>, AtlasTile);

#[derive(Default)]
pub(super) struct GlyphTiles {
    entries: FxHashMap<RenderGlyphParams, Option<Raster>>,
}

impl GlyphTiles {
    pub(super) fn begin_draw(&mut self) {
        // Atlas contents can change between draws, including after device loss.
        self.entries.clear();
    }

    pub(super) fn get_or_build(
        &mut self,
        params: RenderGlyphParams,
        build: impl FnOnce(&RenderGlyphParams) -> Result<Option<Raster>>,
    ) -> Result<Option<Raster>> {
        if let Some(raster) = self.entries.get(&params) {
            return Ok(*raster);
        }
        let raster = build(&params)?;
        if self.entries.len() < MAX_GLYPHS {
            self.entries.insert(params, raster);
        }
        Ok(raster)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontId, GlyphId, point, px};

    fn params() -> RenderGlyphParams {
        RenderGlyphParams {
            font_id: FontId(0),
            glyph_id: GlyphId(1),
            font_size: px(13.),
            subpixel_variant: point(0, 0),
            scale_factor: 2.,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        }
    }

    #[test]
    fn a_tile_belongs_to_one_draw_and_one_raster_configuration() {
        let mut tiles = GlyphTiles::default();
        let mut calls = 0;
        let mut draw = |tiles: &mut GlyphTiles, key| {
            tiles
                .get_or_build(key, |_| {
                    calls += 1;
                    Ok(None)
                })
                .unwrap();
        };
        draw(&mut tiles, params());
        draw(&mut tiles, params());
        draw(
            &mut tiles,
            RenderGlyphParams {
                subpixel_variant: point(1, 0),
                ..params()
            },
        );
        draw(
            &mut tiles,
            RenderGlyphParams {
                dilation: 1,
                ..params()
            },
        );
        draw(
            &mut tiles,
            RenderGlyphParams {
                subpixel_rendering: true,
                ..params()
            },
        );
        draw(
            &mut tiles,
            RenderGlyphParams {
                is_emoji: true,
                ..params()
            },
        );
        draw(
            &mut tiles,
            RenderGlyphParams {
                scale_factor: 1.,
                ..params()
            },
        );
        draw(
            &mut tiles,
            RenderGlyphParams {
                font_size: px(14.),
                ..params()
            },
        );
        draw(
            &mut tiles,
            RenderGlyphParams {
                font_id: FontId(1),
                ..params()
            },
        );
        tiles.begin_draw();
        draw(&mut tiles, params());
        assert_eq!(calls, 9);
    }

    #[test]
    fn failed_rasters_are_retried_and_unique_glyphs_are_bounded() {
        let mut tiles = GlyphTiles::default();
        assert!(
            tiles
                .get_or_build(params(), |_| anyhow::bail!("retry"))
                .is_err()
        );
        assert!(tiles.entries.is_empty());
        for id in 0..1024 {
            tiles
                .get_or_build(
                    RenderGlyphParams {
                        glyph_id: GlyphId(id),
                        ..params()
                    },
                    |_| Ok(None),
                )
                .unwrap();
        }
        assert_eq!(tiles.entries.len(), MAX_GLYPHS);
    }
}
