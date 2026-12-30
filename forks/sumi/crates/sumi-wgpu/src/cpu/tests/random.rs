//! mirin: random primitives' parts, the same for the same seed.

use super::{HEIGHT, WIDTH};
use std::borrow::Cow;
use sumi::{
    AtlasKey, AtlasTile, Background, Bounds, ContentMask, Corners, DevicePixels, Hsla, ImageId,
    PlatformAtlas, RenderImageParams, RenderSvgParams, ScaledPixels, Size, point, size,
};

pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }

    pub(super) fn below(&mut self, most: f32) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0 * most
    }

    pub(super) fn chance(&mut self, of: u32) -> bool {
        self.next() % 100 < of
    }

    /// Whole pixels, or anywhere in them.
    pub(super) fn at(&mut self, most: f32) -> f32 {
        let at = self.below(most);
        if self.chance(50) { at.floor() } else { at }
    }

    pub(super) fn color(&mut self) -> Hsla {
        let alpha = if self.chance(50) {
            1.0
        } else {
            self.below(1.0)
        };
        sumi::hsla(self.below(1.0), self.below(1.0), self.below(1.0), alpha)
    }

    pub(super) fn bounds(&mut self) -> Bounds<ScaledPixels> {
        let (x, y) = (self.at(WIDTH as f32) - 10.0, self.at(HEIGHT as f32) - 10.0);
        let (width, height) = (self.at(80.0) + 1.0, self.at(60.0) + 1.0);
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(y)),
            size: size(ScaledPixels(width), ScaledPixels(height)),
        }
    }

    pub(super) fn mask(&mut self) -> ContentMask<ScaledPixels> {
        if self.chance(70) {
            let whole = size(ScaledPixels(WIDTH as f32), ScaledPixels(HEIGHT as f32));
            return ContentMask {
                bounds: Bounds {
                    origin: point(ScaledPixels(0.0), ScaledPixels(0.0)),
                    size: whole,
                },
            };
        }
        ContentMask {
            bounds: self.bounds(),
        }
    }

    pub(super) fn corners(&mut self, most: f32) -> Corners<ScaledPixels> {
        let mut one = || {
            if self.chance(30) {
                ScaledPixels(0.0)
            } else {
                ScaledPixels(self.at(most))
            }
        };
        Corners {
            top_left: one(),
            top_right: one(),
            bottom_right: one(),
            bottom_left: one(),
        }
    }

    pub(super) fn background(&mut self) -> Background {
        match self.next() % 6 {
            0 => sumi::linear_gradient(
                self.below(360.0),
                sumi::linear_color_stop(self.color(), self.below(0.5)),
                sumi::linear_color_stop(self.color(), 0.5 + self.below(0.5)),
            ),
            1 => sumi::pattern_slash(self.color(), 1.0 + self.below(4.0), 1.0 + self.below(4.0)),
            _ => self.color().into(),
        }
    }
}

/// A tile of random pixels in `atlas`, the same for the same `seed`.
pub(super) fn tile(
    atlas: &dyn PlatformAtlas,
    seed: u64,
    width: i32,
    height: i32,
    color: bool,
) -> AtlasTile {
    let mut random = Random(seed * 7919 + 1);
    let bytes: Vec<u8> = (0..width * height * if color { 4 } else { 1 })
        .map(|_| random.next() as u8)
        .collect();
    let key = if color {
        AtlasKey::Image(RenderImageParams {
            image_id: ImageId(seed as usize),
            frame_index: 0,
        })
    } else {
        AtlasKey::Svg(RenderSvgParams {
            path: format!("{seed}").into(),
            size: Size {
                width: DevicePixels(width),
                height: DevicePixels(height),
            },
        })
    };
    let size = Size {
        width: DevicePixels(width),
        height: DevicePixels(height),
    };
    let mut build = || Ok(Some((size, Cow::Owned(bytes.clone()))));
    atlas
        .get_or_insert_with(key, &mut build)
        .expect("the atlas takes it")
        .expect("a tile")
}
