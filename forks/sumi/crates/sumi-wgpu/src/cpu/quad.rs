//! mirin: quads as `fs_quad` paints them. A row's middle, where only the
//! background shows, is filled as a span; its ends are worked out by pixel.

use super::color::{Fill, Rgba, mix, over, pixel, rgba, shown, solid};
use super::painter::Target;
use super::region::Rect;
use smallvec::SmallVec;
use sumi::{BorderStyle, Quad};

const AA: f32 = 0.5;
const PI: f32 = 3.141_592_6;

/// A quad ready to be asked for its pixels.
struct Shape {
    origin: (f32, f32),
    size: (f32, f32),
    half: (f32, f32),
    /// Top left, top right, bottom right, bottom left.
    radii: [f32; 4],
    /// Top, right, bottom, left.
    widths: [f32; 4],
    dashed: bool,
    border: Rgba,
    fill: Fill,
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

fn fmod(a: f32, b: f32) -> f32 {
    a - b * (a / b).trunc()
}

fn dash_alpha(t: f32, period: f32, length: f32, velocity: f32) -> f32 {
    let centered = fmod(t + period / 2.0 - length / 2.0, period) - period / 2.0;
    (AA - (centered.abs() - length / 2.0) / velocity).clamp(0.0, 1.0)
}

fn corner_velocity(one: f32, other: f32) -> f32 {
    match (one == 0.0, other == 0.0) {
        (true, _) => other,
        (_, true) => one,
        _ => one.min(other),
    }
}

impl Shape {
    fn new(quad: &Quad, target: &mut Target) -> Self {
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

    fn at(&self, x: f32, y: f32) -> u32 {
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

    /// The `dash_alpha` of `fs_quad` where the border is dashed.
    fn dash(
        &self,
        point: (f32, f32),
        c: (f32, f32),
        ccp: (f32, f32),
        is_near_corner: bool,
        radius: f32,
    ) -> f32 {
        let unrounded = self.radii.iter().all(|radius| *radius == 0.0);
        let per_width = 1.0 / 3.0;
        let [w_t, w_r, w_b, w_l] = self.widths;
        let [r_tl, r_tr, r_br, r_bl] = self.radii;
        let (t, mut max_t, velocity);
        if unrounded {
            let is_horizontal = ccp.0 < ccp.1;
            let dashed = (w_b.max(w_t), w_r.max(w_l));
            let width = if is_horizontal { dashed.0 } else { dashed.1 };
            velocity = per_width / width;
            t = if is_horizontal { point.0 } else { point.1 } * velocity;
            max_t = if is_horizontal {
                self.size.0
            } else {
                self.size.1
            } * velocity;
        } else {
            let side = |width: f32| if width <= 0.0 { 0.0 } else { per_width / width };
            let (dv_t, dv_r, dv_b, dv_l) = (side(w_t), side(w_r), side(w_b), side(w_l));
            let s_t = (self.size.0 - r_tl - r_tr) * dv_t;
            let s_r = (self.size.1 - r_tr - r_br) * dv_r;
            let s_b = (self.size.0 - r_br - r_bl) * dv_b;
            let s_l = (self.size.1 - r_bl - r_tl) * dv_l;
            let (cv_tr, cv_br) = (corner_velocity(dv_t, dv_r), corner_velocity(dv_b, dv_r));
            let (cv_bl, cv_tl) = (corner_velocity(dv_b, dv_l), corner_velocity(dv_t, dv_l));
            let quarter = PI / 2.0;
            let upto_r = s_t + r_tr * quarter * cv_tr;
            let upto_br = upto_r + s_r;
            let upto_bl = upto_br + r_br * quarter * cv_br + s_b;
            let upto_l = upto_bl + r_bl * quarter * cv_bl;
            let upto_tl = upto_l + s_l;
            max_t = upto_tl + r_tl * quarter * cv_tl;
            if is_near_corner {
                let along = ccp.1.atan2(ccp.0) * radius;
                (velocity, t) = match (c.0 >= 0.0, c.1 < 0.0) {
                    (true, true) => (cv_tr, upto_r - along * cv_tr),
                    (true, false) => (cv_br, upto_br + along * cv_br),
                    (false, false) => (cv_bl, upto_l - along * cv_bl),
                    (false, true) => (cv_tl, upto_tl + along * cv_tl),
                };
            } else if ccp.0 < ccp.1 {
                (velocity, t) = if c.1 < 0.0 {
                    (dv_t, (point.0 - r_tl) * dv_t)
                } else {
                    (dv_b, upto_bl - (point.0 - r_bl) * dv_b)
                };
            } else {
                (velocity, t) = if c.0 < 0.0 {
                    (dv_l, upto_tl - (point.1 - r_tl) * dv_l)
                } else {
                    (dv_r, upto_r + (point.1 - r_tr) * dv_r)
                };
            }
        }
        let length = 2.0 / 3.0;
        if unrounded {
            max_t -= length;
        }
        if max_t >= 1.0 {
            return dash_alpha(t, max_t / max_t.floor(), length, velocity);
        }
        let gap = max_t - length;
        if unrounded && gap > 0.0 {
            return dash_alpha(t, length + gap, length, velocity);
        }
        1.0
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
    fn spans(
        &self,
        y: f32,
        left: i32,
        right: i32,
        is_solid: bool,
    ) -> SmallVec<[(i32, i32, Option<u32>); 2]> {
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

pub(super) fn paint(quad: &Quad, target: &mut Target) {
    let rect = shown(&quad.bounds, &quad.content_mask.bounds, target.clip);
    if rect.is_empty() {
        return;
    }
    let solid = solid(&quad.background);
    if let Some(color) = solid.filter(|_| super::painter::is_plain(quad)) {
        for y in rect.top..rect.bottom {
            target
                .rows
                .paint(target.canvas.row(y, rect.left, rect.right), color);
        }
        return;
    }
    let shape = Shape::new(quad, target);
    let whole = Rect::filled(&quad.bounds);
    for y in rect.top..rect.bottom {
        let middle = y as f32 + 0.5;
        let mut x = rect.left;
        let spans = shape.spans(middle, whole.left, whole.right, solid.is_some());
        let ends = spans
            .iter()
            .map(|(start, end, color)| (*start, *end, *color));
        for (start, end, color) in ends.chain([(rect.right, rect.right, None)]) {
            let (start, end) = (start.clamp(x, rect.right), end.clamp(x, rect.right));
            for x in x..start {
                target.blend(x, y, shape.at(x as f32 + 0.5, middle));
            }
            x = end;
            if start == end {
                continue;
            }
            match color.or(solid) {
                Some(color) => target.rows.paint(target.canvas.row(y, start, end), color),
                None => {
                    target.scratch.clear();
                    let colors =
                        (start..end).map(|x| pixel(shape.fill.at(x as f32 + 0.5, middle), 1.0));
                    target.scratch.extend(colors);
                    target
                        .rows
                        .over(target.canvas.row(y, start, end), target.scratch);
                }
            }
        }
    }
}
