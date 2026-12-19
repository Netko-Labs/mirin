//! mirin: the atlas and the text system are shared and each takes a lock.
//! Within one draw a repeated glyph can reuse both lookups. Keep only the
//! raster offset and tile, never the position, mask, colour or paint order.

use crate::{AtlasTile, DevicePixels, Hsla, Point, RenderGlyphParams};
use anyhow::Result;
use collections::FxHashMap;

const MAX_GLYPHS: usize = 512;

type Raster = (Point<DevicePixels>, AtlasTile);

#[derive(Default)]
pub(super) struct GlyphTiles {
    // mirin: the same small alphabet repeats for many rows. Index the
    // common case directly. Keep colliding faces, sizes and variants in a
    // separate map under the same limit, never evicting a tile mid-draw.
    slots: Vec<u16>,
    entries: Vec<(RenderGlyphParams, Option<Raster>)>,
    collisions: FxHashMap<RenderGlyphParams, Option<Raster>>,
    last_dilation: Option<(Hsla, u8)>,
}

impl GlyphTiles {
    pub(super) fn begin_draw(&mut self) {
        // Atlas contents can change between draws, including after device loss.
        self.slots.fill(0);
        self.entries.clear();
        self.collisions.clear();
        self.last_dilation = None;
    }

    // mirin: a run of one colour needs one platform luminance calculation.
    #[inline]
    pub(super) fn dilation(&mut self, color: Hsla, compute: impl FnOnce(Hsla) -> u8) -> u8 {
        if let Some((last, value)) = self.last_dilation
            && last == color
        {
            return value;
        }
        let value = compute(color);
        self.last_dilation = Some((color, value));
        value
    }

    #[inline(always)]
    pub(super) fn get_or_build(
        &mut self,
        params: RenderGlyphParams,
        build: impl FnOnce(&RenderGlyphParams) -> Result<Option<Raster>>,
    ) -> Result<Option<Raster>> {
        // mirin: adjacent glyphs, variants and dilations occupy separate
        // slots. The slot is a hint only. Check the full raster key.
        let slot = (params.glyph_id.0 as usize
            ^ params.font_id.0.wrapping_mul(67)
            ^ (usize::from(params.subpixel_variant.x) << 5)
            ^ (usize::from(params.dilation) << 7))
            % MAX_GLYPHS;
        if let Some(&index) = self.slots.get(slot)
            && index != 0
        {
            let (key, tile) = &self.entries[usize::from(index) - 1];
            if key == &params {
                return Ok(*tile);
            }
        }
        self.miss(params, slot, build)
    }

    // mirin: allocating the table, searching colliding keys and fetching a
    // raster from the atlas stay outside the per-glyph hit path.
    #[inline(never)]
    fn miss(
        &mut self,
        params: RenderGlyphParams,
        slot: usize,
        build: impl FnOnce(&RenderGlyphParams) -> Result<Option<Raster>>,
    ) -> Result<Option<Raster>> {
        if self.slots.is_empty() {
            self.slots.resize(MAX_GLYPHS, 0);
        } else if self.slots[slot] != 0
            && let Some(raster) = self.collisions.get(&params)
        {
            return Ok(*raster);
        }
        let raster = build(&params)?;
        if self.entries.len() + self.collisions.len() < MAX_GLYPHS {
            if self.slots[slot] == 0 {
                self.entries.push((params, raster));
                self.slots[slot] = self.entries.len() as u16;
            } else {
                self.collisions.insert(params, raster);
            }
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
    fn a_slot_collision_keeps_both_tiles_until_the_draw_ends() {
        let mut tiles = GlyphTiles::default();
        let mut calls = 0;
        let mut draw = |tiles: &mut GlyphTiles, id| {
            let key = RenderGlyphParams {
                glyph_id: GlyphId(id),
                ..params()
            };
            let raster = tiles
                .get_or_build(key, |_| {
                    calls += 1;
                    let tile = AtlasTile {
                        texture_id: crate::AtlasTextureId {
                            index: 0,
                            kind: crate::AtlasTextureKind::Monochrome,
                        },
                        tile_id: crate::TileId(id),
                        padding: 0,
                        bounds: Default::default(),
                    };
                    Ok(Some((Point::default(), tile)))
                })
                .unwrap()
                .unwrap();
            assert_eq!(raster.1.tile_id, crate::TileId(id));
        };
        let other = 7 + MAX_GLYPHS as u32;
        for id in [7, other, 7, other] {
            draw(&mut tiles, id);
        }
        assert_eq!(tiles.collisions.len(), 1);
        tiles.begin_draw();
        draw(&mut tiles, other);
        assert_eq!(calls, 3);
    }

    #[test]
    fn only_identical_foregrounds_in_one_draw_reuse_dilation() {
        let mut tiles = GlyphTiles::default();
        let ink = crate::white();
        assert_eq!(tiles.dilation(ink, |_| 4), 4);
        assert_eq!(tiles.dilation(ink, |_| unreachable!()), 4);
        assert_eq!(tiles.dilation(ink.opacity(0.5), |_| 2), 2);
        assert_eq!(tiles.dilation(crate::black(), |_| 0), 0);
        tiles.begin_draw();
        assert_eq!(tiles.dilation(crate::black(), |_| 1), 1);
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
        assert_eq!(tiles.entries.len() + tiles.collisions.len(), MAX_GLYPHS);
    }
}
