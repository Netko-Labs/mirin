//! mirin: colours as `shaders.wgsl` works them out, but straight to sRGB
//! bytes.

use super::region::Rect;
use std::rc::Rc;
use sumi::{Bounds, Hsla, ScaledPixels};

/// Red, green, blue and alpha from 0 to 1, the colour not times its alpha.
pub(super) type Rgba = [f32; 4];

pub(super) fn rgba(color: Hsla) -> Rgba {
    let h = color.h * 6.0;
    let c = (1.0 - (2.0 * color.l - 1.0).abs()) * color.s;
    let x = c * (1.0 - (rem(h, 2.0) - 1.0).abs());
    let m = color.l - c / 2.0;
    let (r, g, b) = match h {
        h if (0.0..1.0).contains(&h) => (c, x, 0.0),
        h if (1.0..2.0).contains(&h) => (x, c, 0.0),
        h if (2.0..3.0).contains(&h) => (0.0, c, x),
        h if (3.0..4.0).contains(&h) => (0.0, x, c),
        h if (4.0..5.0).contains(&h) => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m, color.a]
}

#[inline]
pub(super) fn byte(value: f32) -> u32 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32
}

/// The pixel of `color` with `coverage` of its alpha.
#[inline]
pub(super) fn pixel([r, g, b, a]: Rgba, coverage: f32) -> u32 {
    let alpha = (a * coverage).clamp(0.0, 1.0);
    byte(alpha) << 24 | byte(r * alpha) << 16 | byte(g * alpha) << 8 | byte(b * alpha)
}

/// `a` to `b`, as WGSL's `mix`.
#[inline]
pub(super) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    std::array::from_fn(|at| a[at] * (1.0 - t) + b[at] * t)
}

/// `above` over `below`.
#[inline]
pub(super) fn over(below: Rgba, above: Rgba) -> Rgba {
    let kept = below[3] * (1.0 - above[3]);
    let alpha = above[3] + kept;
    if alpha == 0.0 {
        return [0.0; 4];
    }
    let part = |at: usize| (above[at] * above[3] + below[at] * kept) / alpha;
    [part(0), part(1), part(2), alpha]
}

/// `shaders.wgsl`'s `M_PI_F`, one step of `f32` below `consts::PI`: the
/// same angles as the GPU's.
#[allow(clippy::approx_constant)]
pub(super) const PI: f32 = 3.141_592_6;

/// `x % y` as the shader has it: in `f32`, which for large `x` is not
/// Rust's exact `%`. Truncated by casting, not by a call (`trunc` on SSE2).
#[inline]
pub(super) fn rem(x: f32, y: f32) -> f32 {
    x - y * ((x / y) as i64 as f32)
}

/// How text is made as heavy as it looks elsewhere (`shaders.wgsl`), as
/// tables from a glyph's coverage to its alpha, one for each colour.
pub(super) struct Contrast {
    gamma_ratios: [f32; 4],
    amount: f32,
    tables: Vec<(Key, Rc<[u8; 256]>)>,
}

type Key = [u32; 5];

impl Contrast {
    const MOST: usize = 48;

    pub(super) fn new(gamma_ratios: [f32; 4], amount: f32) -> Self {
        Self {
            gamma_ratios,
            amount,
            tables: Vec::new(),
        }
    }

    /// For text whose part of `color` this is has `brightness`.
    pub(super) fn table(&mut self, color: Rgba, brightness: f32) -> Rc<[u8; 256]> {
        let [r, g, b, a] = color.map(f32::to_bits);
        let key = [r, g, b, a, brightness.to_bits()];
        if let Some(at) = self.tables.iter().position(|(known, _)| *known == key) {
            if at > 0 {
                self.tables.swap(at, at - 1);
            }
            return self.tables[at.saturating_sub(1)].1.clone();
        }
        self.tables.truncate(Self::MOST - 1);
        let amount = self.amount * (4.0 * (0.75 - luminance(color))).clamp(0.0, 1.0);
        let [x, y, z, w] = self.gamma_ratios;
        let table = std::array::from_fn(|sample| {
            let sample = sample as f32 / 255.0;
            let alpha = sample * (amount + 1.0) / (sample * amount + 1.0);
            let correction = (x * brightness + y) * alpha + (z * brightness + w);
            byte(color[3] * (alpha + alpha * (1.0 - alpha) * correction)) as u8
        });
        self.tables.push((key, Rc::new(table)));
        self.tables[self.tables.len() - 1].1.clone()
    }
}

pub(super) fn luminance([r, g, b, _]: Rgba) -> f32 {
    0.30 * r + 0.59 * g + 0.11 * b
}

/// The pixels of `bounds` that `mask` and `clip` let through.
#[inline]
pub(super) fn shown(
    bounds: &Bounds<ScaledPixels>,
    mask: &Bounds<ScaledPixels>,
    clip: Rect,
) -> Rect {
    Rect::filled(bounds)
        .intersection(Rect::filled(mask))
        .intersection(clip)
}
