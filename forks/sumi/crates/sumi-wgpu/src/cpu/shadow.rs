//! mirin: shadows as `fs_shadow` paints them. Where a drop shadow's caster
//! hides it all, nothing is worked out.

use super::color::{PI, Rgba, pixel, rgba, shown};
use super::painter::Target;
use super::quad::{box_sdf, radius};
use super::region::Rect;
use sumi::{Bounds, Corners, ScaledPixels, Shadow};

fn erf7(input: f32) -> f32 {
    let x = input.clamp(-10.0, 10.0) * (2.0 / PI.sqrt());
    let xx = x * x;
    let y = x + (0.24295 + (0.03395 + 0.0104 * xx) * xx) * (x * xx);
    y / (1.0 + y * y).sqrt()
}

fn radii_of(corners: &Corners<ScaledPixels>) -> [f32; 4] {
    [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ]
    .map(|radius| radius.0)
}

fn parts(bounds: &Bounds<ScaledPixels>) -> ((f32, f32), (f32, f32)) {
    let origin = (bounds.origin.x.0, bounds.origin.y.0);
    (origin, (bounds.size.width.0, bounds.size.height.0))
}

/// `PreparedBlurredRoundedRect`.
struct Blurred {
    half: (f32, f32),
    s_inv: f32,
    min_edge: f32,
    r1: [f32; 4],
    exponent: [f32; 4],
    scale: [f32; 4],
}

impl Blurred {
    fn new(size: (f32, f32), radii: [f32; 4], sigma: f32) -> Self {
        let s = (sigma * 2.0_f32.sqrt()).max(1e-6);
        let s_inv = 1.0 / s;
        let min_edge = size.0.min(size.1);
        let r_max = 0.5 * min_edge;
        let r0 = radii.map(|r| (r * r + 1.15 * 1.15 * s * s).sqrt().min(r_max));
        let r1 = radii.map(|r| (r * r + 4.0 * s * s).sqrt().min(r_max));
        let half_extent = (0.5 * s_inv * size.0, 0.5 * s_inv * size.1);
        let delta = 1.25
            * s
            * ((-half_extent.0 * half_extent.0).exp() - (-half_extent.1 * half_extent.1).exp());
        let adjusted = (size.0 + delta.min(0.0), size.1 - delta.max(0.0));
        let peak = radii.map(|r| s_inv * 0.5 * (adjusted.0.max(adjusted.1) - 0.5 * r));
        Self {
            half: (0.5 * adjusted.0, 0.5 * adjusted.1),
            s_inv,
            min_edge,
            r1,
            exponent: std::array::from_fn(|at| 2.0 * r1[at] / r0[at]),
            scale: peak.map(|peak| 0.5 * erf7(peak)),
        }
    }

    fn at(&self, c: (f32, f32)) -> f32 {
        let (r1, exponent, scale) = (
            radius(c, self.r1),
            radius(c, self.exponent),
            radius(c, self.scale),
        );
        let p0 = (
            c.0.abs() - (self.half.0 - r1),
            c.1.abs() - (self.half.1 - r1),
        );
        let p1 = (p0.0.max(0.0), p0.1.max(0.0));
        let positive = if p1.0 > 0.0 && p1.1 > 0.0 {
            (p1.0.powf(exponent) + p1.1.powf(exponent)).powf(1.0 / exponent)
        } else {
            p1.0 + p1.1
        };
        let d = positive + p0.0.max(p0.1).min(0.0) - r1;
        scale * (erf7(self.s_inv * (self.min_edge + d)) - erf7(self.s_inv * d))
    }

    /// Whether `c` is on a straight edge above or below the core, where `at`
    /// is the same along the row on each side of the middle: there `p1.0` is
    /// zero and the larger of `p0` is `p0.1`.
    fn is_flat_row(&self, c: (f32, f32)) -> bool {
        let r1 = radius(c, self.r1);
        c.0.abs() - (self.half.0 - r1) <= 0.0 && c.1.abs() - (self.half.1 - r1) >= 0.0
    }

    /// As `is_flat_row`, on a straight edge left or right of the core, where
    /// `at` is the same down the column above and below the middle.
    fn is_flat_column(&self, c: (f32, f32)) -> bool {
        let r1 = radius(c, self.r1);
        c.1.abs() - (self.half.1 - r1) <= 0.0 && c.0.abs() - (self.half.0 - r1) >= 0.0
    }
}

/// The blur found on straight edges: along this row, by side of the middle,
/// and down each column of the shadow's rectangle, by half.
struct Edges {
    row: [Option<f32>; 2],
    columns: Vec<[Option<f32>; 2]>,
    left: i32,
}

struct Prepared<'a> {
    shadow: &'a Shadow,
    color: Rgba,
    blurred: Option<Blurred>,
    shape: ((f32, f32), (f32, f32)),
    shape_radii: [f32; 4],
    radii: [f32; 4],
}

impl Prepared<'_> {
    fn at(&self, x: f32, y: f32) -> u32 {
        self.finish(self.alpha(x, y), x, y)
    }

    fn alpha(&self, x: f32, y: f32) -> f32 {
        let (origin, size) = self.shape;
        match &self.blurred {
            None => (0.5 - box_sdf((x, y), origin, size, self.shape_radii)).clamp(0.0, 1.0),
            Some(blurred) => blurred.at((x - origin.0 - size.0 / 2.0, y - origin.1 - size.1 / 2.0)),
        }
    }

    fn finish(&self, mut alpha: f32, x: f32, y: f32) -> u32 {
        let shadow = self.shadow;
        if shadow.inset.as_bool() {
            let (origin, size) = parts(&shadow.bounds);
            alpha =
                (1.0 - alpha) * (0.5 - box_sdf((x, y), origin, size, self.radii)).clamp(0.0, 1.0);
        } else {
            alpha *= self.cut(x, y);
        }
        pixel(self.color, alpha)
    }

    /// How much of a drop shadow shows at `x`, `y`: none inside its caster.
    fn cut(&self, x: f32, y: f32) -> f32 {
        let caster = &self.shadow.caster_bounds;
        if caster.size.width.0 > 0.0 && caster.size.height.0 > 0.0 {
            let (origin, size) = parts(caster);
            (0.5 + box_sdf((x, y), origin, size, self.radii)).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// `at`, with the blur of straight edges taken from `edges`. Where the
    /// cut is none the pixel is none, whatever the blur: `pixel` of zero.
    fn at_in(&self, x: f32, y: f32, edges: &mut Edges, column: usize) -> u32 {
        let Some(blurred) = self
            .blurred
            .as_ref()
            .filter(|_| !self.shadow.inset.as_bool())
        else {
            return self.at(x, y);
        };
        let cut = self.cut(x, y);
        if cut == 0.0 {
            return 0;
        }
        let (origin, size) = self.shape;
        let c = (x - origin.0 - size.0 / 2.0, y - origin.1 - size.1 / 2.0);
        let alpha = if blurred.is_flat_row(c) {
            *edges.row[usize::from(c.0 < 0.0)].get_or_insert_with(|| blurred.at(c))
        } else if blurred.is_flat_column(c) {
            *edges.columns[column][usize::from(c.1 < 0.0)].get_or_insert_with(|| blurred.at(c))
        } else {
            blurred.at(c)
        };
        pixel(self.color, alpha * cut)
    }
}

/// The pixels the caster of a drop shadow covers whole, where it shows nothing.
fn hidden(shadow: &Shadow, radii: [f32; 4]) -> Rect {
    let caster = &shadow.caster_bounds;
    if shadow.inset.as_bool() || caster.size.width.0 <= 0.0 || caster.size.height.0 <= 0.0 {
        return Rect::default();
    }
    let inset = radii.iter().fold(0.0_f32, |most, radius| most.max(*radius)) + 1.0;
    let (origin, size) = parts(caster);
    Rect::new(
        (origin.0 + inset).ceil() as i32,
        (origin.1 + inset).ceil() as i32,
        (origin.0 + size.0 - inset).floor() as i32,
        (origin.1 + size.1 - inset).floor() as i32,
    )
}

pub(super) fn paint(shadow: &Shadow, target: &mut Target) {
    let rect = shown(&shadow.bounds, &shadow.content_mask.bounds, target.clip);
    if rect.is_empty() {
        return;
    }
    let radii = radii_of(&shadow.corner_radii);
    let shape_radii = radii_of(&shadow.shape_corner_radii);
    let blur = shadow.blur_radius.0;
    let prepared = Prepared {
        shadow,
        color: rgba(shadow.color),
        blurred: (blur != 0.0)
            .then(|| Blurred::new(parts(&shadow.shape_bounds).1, shape_radii, blur)),
        shape: parts(&shadow.shape_bounds),
        shape_radii,
        radii,
    };
    let hidden = hidden(shadow, radii);
    paint_rows(&prepared, rect, hidden, |x, y, above| {
        target.blend(x, y, above)
    });
}

/// Every pixel of `rect` but those `hidden`, as `Prepared::at` has it.
fn paint_rows(prepared: &Prepared, rect: Rect, hidden: Rect, mut put: impl FnMut(i32, i32, u32)) {
    let mut edges = Edges {
        row: [None; 2],
        columns: vec![[None; 2]; rect.width().max(0) as usize],
        left: rect.left,
    };
    for y in rect.top..rect.bottom {
        let middle = y as f32 + 0.5;
        let skip = if (hidden.top..hidden.bottom).contains(&y) {
            hidden.left.max(rect.left)..hidden.right.min(rect.right)
        } else {
            0..0
        };
        edges.row = [None; 2];
        for x in rect.left..rect.right {
            if skip.contains(&x) {
                continue;
            }
            let column = (x - edges.left) as usize;
            put(
                x,
                y,
                prepared.at_in(x as f32 + 0.5, middle, &mut edges, column),
            );
        }
    }
}

#[cfg(test)]
#[path = "shadow_tests.rs"]
mod tests;
