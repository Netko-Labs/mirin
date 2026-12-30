//! mirin: glyphs and pictures from the atlas, as `fs_mono_sprite` and
//! `fs_poly_sprite` paint them. One drawn at its tile's size on whole pixels
//! is its tile's rows; any other is sampled as the GPU's linear sampler does.

use super::atlas::Texture;
use super::color::{Rgba, byte, luminance, pixel, rgba, shown};
use super::painter::Target;
use super::quad::box_sdf;
use sumi::{
    AtlasTile, Bounds, MonochromeSprite, PolychromeSprite, ScaledPixels, TransformationMatrix,
};

const GRAYSCALE: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// Where a sprite drawn at its tile's size on whole pixels starts in it, by device pixel.
fn aligned(bounds: &Bounds<ScaledPixels>, tile: &AtlasTile) -> Option<(i32, i32)> {
    let (x, y) = (bounds.origin.x.0, bounds.origin.y.0);
    let is_whole = x.fract() == 0.0 && y.fract() == 0.0;
    let size = tile.bounds.size;
    let is_tile_sized =
        bounds.size.width.0 == size.width.0 as f32 && bounds.size.height.0 == size.height.0 as f32;
    (is_whole && is_tile_sized).then(|| {
        (
            tile.bounds.origin.x.0 - x as i32,
            tile.bounds.origin.y.0 - y as i32,
        )
    })
}

/// The texel at `x`, `y`, as far as the texture reaches (`ClampToEdge`).
#[inline]
fn texel(texture: &Texture, x: i32, y: i32) -> [f32; 4] {
    let x = x.clamp(0, texture.width as i32 - 1) as usize;
    let y = y.clamp(0, texture.height as i32 - 1) as usize;
    let bytes = texture.row(x, y, 1);
    match bytes {
        [r] => [f32::from(*r) / 255.0, 0.0, 0.0, 1.0],
        [b, g, r, a] => [*r, *g, *b, *a].map(|part| f32::from(part) / 255.0),
        _ => [0.0; 4],
    }
}

/// Linear filtering at `u`, `v` in texels.
fn sample(texture: &Texture, u: f32, v: f32) -> [f32; 4] {
    let (u, v) = (u - 0.5, v - 0.5);
    let (x, y) = (u.floor(), v.floor());
    let (fx, fy) = (u - x, v - y);
    let (x, y) = (x as i32, y as i32);
    let row = |y| {
        let (left, right) = (texel(texture, x, y), texel(texture, x + 1, y));
        std::array::from_fn::<f32, 4, _>(|at| left[at] * (1.0 - fx) + right[at] * fx)
    };
    let (top, bottom) = (row(y), row(y + 1));
    std::array::from_fn(|at| top[at] * (1.0 - fy) + bottom[at] * fy)
}

/// Where in a sprite of `bounds` drawn with `transform` the pixel whose middle
/// is at `x`, `y` is, from 0 to 1 across it.
struct Inverse {
    matrix: [[f32; 2]; 2],
    translation: [f32; 2],
    origin: (f32, f32),
    size: (f32, f32),
}

impl Inverse {
    fn new(transform: &TransformationMatrix, bounds: &Bounds<ScaledPixels>) -> Option<Self> {
        let [[a, b], [c, d]] = transform.rotation_scale;
        let determinant = a * d - b * c;
        if determinant == 0.0 {
            return None;
        }
        Some(Self {
            matrix: [
                [d / determinant, -b / determinant],
                [-c / determinant, a / determinant],
            ],
            translation: transform.translation,
            origin: (bounds.origin.x.0, bounds.origin.y.0),
            size: (bounds.size.width.0, bounds.size.height.0),
        })
    }

    #[inline]
    fn unit(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y) = (x - self.translation[0], y - self.translation[1]);
        let [[a, b], [c, d]] = self.matrix;
        let (x, y) = (a * x + b * y, c * x + d * y);
        (
            (x - self.origin.0) / self.size.0,
            (y - self.origin.1) / self.size.1,
        )
    }
}

pub(super) fn paint_monochrome(sprite: &MonochromeSprite, target: &mut Target) {
    let drawn = sprite.transformation.transform_bounds(sprite.bounds);
    let rect = shown(&drawn, &sprite.content_mask.bounds, target.clip);
    let Some(texture) = target
        .atlas
        .texture(sprite.tile.texture_id)
        .filter(|_| !rect.is_empty())
    else {
        return;
    };
    let color = rgba(sprite.color);
    let table = target.contrast.table(color, luminance(color));
    let straight = byte(color[0]) << 16 | byte(color[1]) << 8 | byte(color[2]);
    let is_unit = sprite.transformation == TransformationMatrix::unit();
    if let Some((dx, dy)) = aligned(&sprite.bounds, &sprite.tile).filter(|_| is_unit) {
        for y in rect.top..rect.bottom {
            let samples = texture.row(
                (rect.left + dx) as usize,
                (y + dy) as usize,
                rect.width() as usize,
            );
            target.coverage.clear();
            target
                .coverage
                .extend(samples.iter().map(|sample| table[*sample as usize]));
            target.rows.stencil(
                target.canvas.row(y, rect.left, rect.right),
                target.coverage,
                straight,
            );
        }
        return;
    }
    let Some(inverse) = Inverse::new(&sprite.transformation, &sprite.bounds) else {
        return;
    };
    let tile = &sprite.tile.bounds;
    for y in rect.top..rect.bottom {
        for x in rect.left..rect.right {
            let (u, v) = inverse.unit(x as f32 + 0.5, y as f32 + 0.5);
            if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                continue;
            }
            let u = tile.origin.x.0 as f32 + u * tile.size.width.0 as f32;
            let v = tile.origin.y.0 as f32 + v * tile.size.height.0 as f32;
            let covered = sample(texture, u, v)[0];
            let alpha = f32::from(table[byte(covered) as usize]) / 255.0;
            target.blend(x, y, pixel([color[0], color[1], color[2], 1.0], alpha));
        }
    }
}

pub(super) fn paint_polychrome(sprite: &PolychromeSprite, target: &mut Target) {
    let rect = shown(&sprite.bounds, &sprite.content_mask.bounds, target.clip);
    let Some(texture) = target
        .atlas
        .texture(sprite.tile.texture_id)
        .filter(|_| !rect.is_empty())
    else {
        return;
    };
    let corners = &sprite.corner_radii;
    let radii = [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ]
    .map(|r| r.0);
    let is_simple = radii.iter().all(|radius| *radius == 0.0) && !sprite.grayscale.as_bool();
    if let Some((dx, dy)) = aligned(&sprite.bounds, &sprite.tile).filter(|_| is_simple) {
        let opacity = byte(sprite.opacity);
        for y in rect.top..rect.bottom {
            let texels = texture.row(
                (rect.left + dx) as usize,
                (y + dy) as usize,
                rect.width() as usize,
            );
            target.scratch.clear();
            target.scratch.extend(
                texels
                    .chunks_exact(4)
                    .map(|bgra| premultiplied(bgra, opacity)),
            );
            target
                .rows
                .over(target.canvas.row(y, rect.left, rect.right), target.scratch);
        }
        return;
    }
    let tile = &sprite.tile.bounds;
    let low = (tile.origin.x.0 as f32 + 0.5, tile.origin.y.0 as f32 + 0.5);
    let high = (
        low.0 + tile.size.width.0 as f32 - 1.0,
        low.1 + tile.size.height.0 as f32 - 1.0,
    );
    let origin = (sprite.bounds.origin.x.0, sprite.bounds.origin.y.0);
    let size = (sprite.bounds.size.width.0, sprite.bounds.size.height.0);
    for y in rect.top..rect.bottom {
        for x in rect.left..rect.right {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let u = tile.origin.x.0 as f32 + (px - origin.0) / size.0 * tile.size.width.0 as f32;
            let v = tile.origin.y.0 as f32 + (py - origin.1) / size.1 * tile.size.height.0 as f32;
            let mut color: Rgba = sample(texture, u.clamp(low.0, high.0), v.clamp(low.1, high.1));
            if sprite.grayscale.as_bool() {
                let gray =
                    color[0] * GRAYSCALE[0] + color[1] * GRAYSCALE[1] + color[2] * GRAYSCALE[2];
                color = [gray, gray, gray, color[3]];
            }
            let covered = if is_simple {
                1.0
            } else {
                (0.5 - box_sdf((px, py), origin, size, radii)).clamp(0.0, 1.0)
            };
            target.blend(x, y, pixel(color, sprite.opacity * covered));
        }
    }
}

/// A straight `bgra` texel times its alpha and `opacity`, as a pixel.
#[inline]
fn premultiplied(bgra: &[u8], opacity: u32) -> u32 {
    let by_255 = |value: u32| (value + 128 + ((value + 128) >> 8)) >> 8;
    let alpha = by_255(u32::from(bgra[3]) * opacity);
    let part = |at: usize| by_255(u32::from(bgra[at]) * alpha);
    alpha << 24 | part(2) << 16 | part(1) << 8 | part(0)
}
