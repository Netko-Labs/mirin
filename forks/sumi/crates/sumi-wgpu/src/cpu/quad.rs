//! mirin: quads' pixels as `fs_quad` works them out, and the parts of a
//! row that are one colour (`stamp.rs` paints them).

use super::color::{Rgba, mix, over, pixel, rgba};
use super::fill::Fill;
use super::painter::Target;
use super::stamp::Span;
use smallvec::SmallVec;
use sumi::{BorderStyle, Quad};

mod dash;

const AA: f32 = 0.5;
const PI: f32 = 3.141_592_6;

/// A quad ready to be asked for its pixels.
pub(super) struct Shape {
    origin: (f32, f32),
    size: (f32, f32),
    half: (f32, f32),
    /// Top left, top right, bottom right, bottom left.
    radii: [f32; 4],
    /// Top, right, bottom, left.
    widths: [f32; 4],
    dashed: bool,
    border: Rgba,
    pub(super) fill: Fill,
}

pub(super) fn radius(c: (f32, f32), radii: [f32; 4]) -> f32 {
    match (c.0 < 0.0, c.1 < 0.0) {
        (true, true) => radii[0],
        (true, false) => radii[3],
        (false, true) => radii[1],
        (false, false) => radii[2],
    }
}

/// `quad_sdf_impl`.
#[inline]
pub(super) fn sdf(ccp: (f32, f32), radius: f32) -> f32 {
    if radius == 0.0 {
        return ccp.0.max(ccp.1);
    }
    let (x, y) = (ccp.0.max(0.0), ccp.1.max(0.0));
    let outside = (x * x + y * y).sqrt();
    outside + ccp.0.max(ccp.1).min(0.0) - radius
}

/// `quad_sdf`, for a box at `origin` of `size`.
pub(super) fn box_sdf(p: (f32, f32), origin: (f32, f32), size: (f32, f32), radii: [f32; 4]) -> f32 {
    let half = (size.0 / 2.0, size.1 / 2.0);
    let c = (p.0 - origin.0 - half.0, p.1 - origin.1 - half.1);
    let radius = radius(c, radii);
    sdf(
        (c.0.abs() - half.0 + radius, c.1.abs() - half.1 + radius),
        radius,
    )
}

fn quarter_ellipse(p: (f32, f32), radii: (f32, f32)) -> f32 {
    let (x, y) = (p.0 / radii.0, p.1 / radii.1);
    let unit = (x * x + y * y).sqrt() - 1.0;
    unit * (radii.0 + radii.1) * -0.5
}

impl Shape {
    pub(super) fn new(quad: &Quad, target: &mut Target) -> Self {
        let corners = &quad.corner_radii;
        let widths = &quad.border_widths;
        let size = (quad.bounds.size.width.0, quad.bounds.size.height.0);
        Self {
            origin: (quad.bounds.origin.x.0, quad.bounds.origin.y.0),
            size,
            half: (size.0 / 2.0, size.1 / 2.0),
            radii: [
                corners.top_left,
                corners.top_right,
                corners.bottom_right,
                corners.bottom_left,
            ]
            .map(|radius| radius.0),
            widths: [widths.top, widths.right, widths.bottom, widths.left].map(|width| width.0),
            dashed: quad.border_style == BorderStyle::Dashed,
            border: rgba(quad.border_color),
            fill: Fill::new(&quad.background, &quad.bounds, target.ramps),
        }
    }

    /// What decides a pixel: where it is from the middle, its corner's
    /// radius, its borders' widths as reduced, from its corner.
    #[inline]
    fn place(&self, x: f32, y: f32) -> ((f32, f32), f32, (f32, f32), (f32, f32)) {
        let c = (
            x - self.origin.0 - self.half.0,
            y - self.origin.1 - self.half.1,
        );
        let radius = radius(c, self.radii);
        let border = (
            if c.0 < 0.0 {
                self.widths[3]
            } else {
                self.widths[1]
            },
            if c.1 < 0.0 {
                self.widths[0]
            } else {
                self.widths[2]
            },
        );
        let reduced = (
            if border.0 == 0.0 { -AA } else { border.0 },
            if border.1 == 0.0 { -AA } else { border.1 },
        );
        let corner = (c.0.abs() - self.half.0, c.1.abs() - self.half.1);
        (c, radius, reduced, corner)
    }

    /// Whether only the background shows at the pixel whose middle this is.
    #[inline]
    fn is_inside(&self, x: f32, y: f32) -> bool {
        let (_, radius, reduced, corner) = self.place(x, y);
        let is_near_corner = corner.0 + radius >= 0.0 && corner.1 + radius >= 0.0;
        corner.0 + reduced.0 < -AA && corner.1 + reduced.1 < -AA && !is_near_corner
    }

    pub(super) fn at(&self, x: f32, y: f32) -> u32 {
        let background = self.fill.at(x, y);
        let (c, radius, reduced, corner) = self.place(x, y);
        let ccp = (corner.0 + radius, corner.1 + radius);
        let is_near_corner = ccp.0 >= 0.0 && ccp.1 >= 0.0;
        let straight = (corner.0 + reduced.0, corner.1 + reduced.1);
        if straight.0 < -AA && straight.1 < -AA && !is_near_corner {
            return pixel(background, 1.0);
        }
        let outer = sdf(ccp, radius);
        let inner = if ccp.0 <= 0.0 || ccp.1 <= 0.0 {
            -straight.0.max(straight.1)
        } else if straight.0 > 0.0 || straight.1 > 0.0 {
            -1.0
        } else if reduced.0 == reduced.1 {
            -(outer + reduced.0)
        } else {
            let radii = ((radius - reduced.0).max(0.0), (radius - reduced.1).max(0.0));
            quarter_ellipse(ccp, radii)
        };
        let mut color = background;
        if inner.max(outer) < AA {
            let mut border = self.border;
            if self.dashed {
                let point = (x - self.origin.0, y - self.origin.1);
                border[3] *= self.dash(point, c, ccp, is_near_corner, radius);
            }
            color = mix(
                background,
                over(background, border),
                (AA - inner).clamp(0.0, 1.0),
            );
        }
        pixel(color, (AA - outer).clamp(0.0, 1.0))
    }

    /// Whether the pixel whose middle is at `x`, `y` looks as every pixel
    /// of its half of the row from it to the middle does: past the corners,
    /// and nearer the row's border than the sides'. Only for one colour of
    /// background and a border not dashed.
    #[inline]
    fn is_even(&self, x: f32, y: f32) -> bool {
        let (_, radius, reduced, corner) = self.place(x, y);
        let ccp = (corner.0 + radius, corner.1 + radius);
        ccp.0 < 0.0 && ccp.0 <= ccp.1 && corner.0 + reduced.0 <= corner.1 + reduced.1
    }

    /// The parts of row `y`, between `left` and `right`, that are one
    /// colour: the background (`None`) or a pixel.
    pub(super) fn spans(
        &self,
        y: f32,
        left: i32,
        right: i32,
        is_solid: bool,
    ) -> SmallVec<[Span; 2]> {
        let mut spans = SmallVec::new();
        if right <= left {
            return spans;
        }
        let middle = ceil(self.origin.0 + self.half.0 - 0.5).clamp(left, right);
        let at = |x: i32| x as f32 + 0.5;
        let inside = |x: i32| self.is_inside(at(x), y);
        let probe = middle.min(right - 1);
        if inside(probe) {
            let start = first(left, probe, inside);
            let end = first(probe, right, |x| !inside(x));
            spans.push((start, end, None));
        } else if is_solid && !self.dashed {
            let even = |x: i32| self.is_even(at(x), y);
            let start = first(left, middle, even);
            if start < middle {
                spans.push((start, middle, Some(self.at(at(middle - 1), y))));
            }
            let end = first(middle, right, |x| !even(x));
            if middle < end {
                spans.push((middle, end, Some(self.at(at(middle), y))));
            }
        }
        spans
    }
}

/// The first of `low..high` where `is` holds, which then holds to `high`; `high` if none.
#[inline]
fn first(mut low: i32, mut high: i32, is: impl Fn(i32) -> bool) -> i32 {
    while low < high {
        let at = low + (high - low) / 2;
        if is(at) { high = at } else { low = at + 1 }
    }
    low
}

#[inline]
fn ceil(value: f32) -> i32 {
    let whole = value as i32;
    whole + i32::from((whole as f32) < value)
}
