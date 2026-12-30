//! mirin: colours as `shaders.wgsl` works them out, but straight to sRGB
//! bytes, and gradients through a table.

use super::region::Rect;
use std::rc::Rc;
use sumi::{Background, BackgroundKind, Bounds, ColorSpace, Hsla, LinearColorStop, ScaledPixels};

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

fn to_srgb(linear: f32) -> f32 {
    if linear < 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

fn to_linear(srgb: f32) -> f32 {
    if srgb < 0.040_45 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}

fn to_oklab([r, g, b, a]: Rgba) -> Rgba {
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        a,
    ]
}

fn from_oklab([lightness, a, b, alpha]: Rgba) -> Rgba {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        alpha,
    ]
}

const STEPS: usize = 256;

/// A gradient's colours from its first stop to its last.
type Ramp = [Rgba; STEPS + 1];

fn ramp(stops: &[LinearColorStop; 2], space: ColorSpace) -> Ramp {
    let ends = stops.map(|stop| {
        let color = rgba(stop.color);
        match space {
            ColorSpace::Oklab => to_oklab(color),
            ColorSpace::Srgb => {
                let [r, g, b, a] = color;
                [to_srgb(r), to_srgb(g), to_srgb(b), a]
            }
        }
    });
    std::array::from_fn(|at| {
        let color = mix(ends[0], ends[1], at as f32 / STEPS as f32);
        match space {
            ColorSpace::Oklab => from_oklab(color),
            ColorSpace::Srgb => {
                let [r, g, b, a] = color;
                [to_linear(r), to_linear(g), to_linear(b), a]
            }
        }
    })
}

/// The gradients painted lately.
#[derive(Default)]
pub(super) struct Ramps(Vec<(Background, Rc<Ramp>)>);

impl Ramps {
    const MOST: usize = 16;

    fn get(
        &mut self,
        background: &Background,
        stops: &[LinearColorStop; 2],
        space: ColorSpace,
    ) -> Rc<Ramp> {
        if let Some((_, known)) = self.0.iter().find(|(known, _)| known == background) {
            return known.clone();
        }
        if self.0.len() == Self::MOST {
            self.0.remove(0);
        }
        let made = Rc::new(ramp(stops, space));
        self.0.push((*background, made.clone()));
        made
    }
}

/// A background ready to be asked for its pixels.
pub(super) enum Fill {
    Solid(Rgba),
    Gradient {
        ramp: Rc<Ramp>,
        x: f32,
        y: f32,
        start: f32,
    },
    Slash {
        color: Rgba,
        origin: (f32, f32),
        period: f32,
        threshold: f32,
    },
    Checkerboard {
        color: Rgba,
        origin: (f32, f32),
        size: f32,
    },
}

/// `x % y` as the shader has it: in `f32`, which for large `x` is not
/// Rust's exact `%`.
#[inline]
pub(super) fn rem(x: f32, y: f32) -> f32 {
    x - y * (x / y).trunc()
}

/// As the shader has it, for the same angles.
const PI: f32 = 3.141_592_6;

/// Ordered (Bayer 4x4) dithering, from -1 to 1.
fn dither(x: f32, y: f32) -> f32 {
    let (x, y) = (x as u32 & 3, y as u32 & 3);
    let z = x ^ y;
    let threshold = (z & 1) << 3 | (y & 1) << 2 | (z & 2) | (y & 2) >> 1;
    (threshold as f32 + 0.5) / 8.0 - 1.0
}

impl Fill {
    pub(super) fn new(
        background: &Background,
        bounds: &Bounds<ScaledPixels>,
        ramps: &mut Ramps,
    ) -> Self {
        let origin = (bounds.origin.x.0, bounds.origin.y.0);
        let (width, height) = (bounds.size.width.0, bounds.size.height.0);
        match background.kind() {
            BackgroundKind::Solid(color) => Self::Solid(rgba(color)),
            BackgroundKind::LinearGradient {
                angle,
                stops,
                color_space,
            } => {
                let radians = (rem(angle, 360.0) - 90.0) * PI / 180.0;
                let (mut x, mut y) = (radians.cos(), radians.sin());
                if width > height {
                    y *= height / width;
                } else {
                    x *= width / height;
                }
                let extent = if x.abs() > y.abs() { width } else { height };
                let length = (x * x + y * y).sqrt();
                let span = stops[1].percentage - stops[0].percentage;
                let offset = 0.5 - stops[0].percentage;
                let scale = if span == 0.0 { 1e30 } else { 1.0 / span };
                let (mut step, mut start) = ((0.0, 0.0), 0.0);
                if length != 0.0 && extent != 0.0 {
                    let along = scale / (length * extent);
                    step = (x * along, y * along);
                    start = offset * scale;
                }
                let middle = (origin.0 + width * 0.5, origin.1 + height * 0.5);
                Self::Gradient {
                    ramp: ramps.get(background, &stops, color_space),
                    x: step.0,
                    y: step.1,
                    start: start - middle.0 * step.0 - middle.1 * step.1,
                }
            }
            BackgroundKind::PatternSlash { color, height } => {
                let stripe = height / 65535.0 / 255.0;
                let gap = rem(height, 65535.0) / 255.0;
                let period = (stripe + gap) * (PI / 4.0).sin();
                Self::Slash {
                    color: rgba(color),
                    origin,
                    period,
                    threshold: period * (stripe / (stripe + gap)) / 2.0,
                }
            }
            BackgroundKind::Checkerboard { color, size } => Self::Checkerboard {
                color: rgba(color),
                origin,
                size,
            },
        }
    }

    /// The colour at the middle of a pixel.
    pub(super) fn at(&self, x: f32, y: f32) -> Rgba {
        match self {
            Self::Solid(color) => *color,
            Self::Gradient {
                ramp,
                x: across,
                y: down,
                start,
            } => {
                let along = (x * across + y * down + start).clamp(0.0, 1.0) * STEPS as f32;
                let step = (along as usize).min(STEPS - 1);
                let [r, g, b, a] = mix(ramp[step], ramp[step + 1], along - step as f32);
                let shift = dither(x, y) / 255.0;
                [r + shift, g + shift, b + shift, a + shift * 1.5]
            }
            Self::Slash {
                color: [r, g, b, a],
                origin,
                period,
                threshold,
            } => {
                let across = (PI / 4.0).cos() * (x - origin.0) + (PI / 4.0).sin() * (y - origin.1);
                let stripe = rem(across, *period);
                let distance = stripe.min(*period - stripe) - threshold;
                [*r, *g, *b, a * (0.5 - distance).clamp(0.0, 1.0)]
            }
            Self::Checkerboard {
                color: [r, g, b, a],
                origin,
                size,
            } => {
                let cells = ((x - origin.0) / size).floor() + ((y - origin.1) / size).floor();
                [*r, *g, *b, a * rem(cells, 2.0).clamp(0.0, 1.0)]
            }
        }
    }
}

/// The one pixel a background is, where it is one.
pub(super) fn solid(background: &Background) -> Option<u32> {
    match background.kind() {
        BackgroundKind::Solid(color) => Some(pixel(rgba(color), 1.0)),
        _ => None,
    }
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
