//! mirin: the dashes of a dashed border, as `fs_quad` lays them out.

use super::{AA, PI, Shape};
use crate::cpu::color::rem;

impl Shape {
    /// The `dash_alpha` of `fs_quad` where the border is dashed.
    pub(super) fn dash(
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
}

/// A side without border has no velocity, and `0 / 0` here: the GPU's
/// `saturate` makes that 0, where `clamp` would keep it NaN.
#[allow(clippy::manual_clamp)]
fn dash_alpha(t: f32, period: f32, length: f32, velocity: f32) -> f32 {
    let centered = rem(t + period / 2.0 - length / 2.0, period) - period / 2.0;
    (AA - (centered.abs() - length / 2.0) / velocity)
        .max(0.0)
        .min(1.0)
}

fn corner_velocity(one: f32, other: f32) -> f32 {
    match (one == 0.0, other == 0.0) {
        (true, _) => other,
        (_, true) => one,
        _ => one.min(other),
    }
}
