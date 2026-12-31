//! mirin: paths as `fs_path_tile` paints them, tile by tile.

use super::color::pixel;
use super::fill::{Fill, solid};
use super::painter::Target;
use super::region::Rect;
use sumi::{PaintedPath, PathCurve, PathTile, Point};

fn root(a: f32, b: f32, c: f32, direction: f32) -> f32 {
    let discriminant = (b * b - 4.0 * a * c).max(0.0);
    let denominator = b + direction * discriminant.sqrt();
    if denominator == 0.0 {
        return 0.0;
    }
    (-2.0 * c / denominator).clamp(0.0, 1.0)
}

fn add_winding(
    curve: &PathCurve,
    center: (f32, f32),
    winding: &mut (f32, f32),
    weight: &mut (f32, f32),
) {
    let (p0, p1) = (curve.p0, curve.p1);
    let (min_x, max_x) = (p0.x.min(p1.x), p0.x.max(p1.x));
    if p0.y <= center.1 && center.1 < p1.y {
        if max_x <= center.0 - 0.5 {
            winding.0 += curve.sign;
        } else {
            let t = root(curve.a.y, curve.b.y, p0.y - center.1, 1.0);
            let x = (curve.a.x * t + curve.b.x) * t + p0.x;
            let distance = center.0 - x;
            winding.0 += curve.sign * (distance + 0.5).clamp(0.0, 1.0);
            weight.0 = weight.0.max((1.0 - 2.0 * distance.abs()).clamp(0.0, 1.0));
        }
    }
    if min_x <= center.0 && center.0 < max_x {
        let direction = if p1.x > p0.x { 1.0 } else { -1.0 };
        if p1.y <= center.1 - 0.5 {
            winding.1 -= curve.sign * direction;
        } else if p0.y < center.1 + 0.5 {
            let t = root(curve.a.x, curve.b.x, p0.x - center.0, direction);
            let y = (curve.a.y * t + curve.b.y) * t + p0.y;
            let distance = center.1 - y;
            winding.1 -= curve.sign * direction * (distance + 0.5).clamp(0.0, 1.0);
            weight.1 = weight.1.max((1.0 - 2.0 * distance.abs()).clamp(0.0, 1.0));
        }
    }
}

fn correct(
    endpoint: Point<f32>,
    step: f32,
    reference: Point<f32>,
    center: (f32, f32),
    winding: &mut (f32, f32),
) {
    if endpoint.x <= reference.x {
        let below = |y: f32| f32::from(u8::from(endpoint.y <= y));
        winding.0 -= step * (below(center.1) - below(reference.y));
    }
    if endpoint.y <= reference.y && endpoint.x <= center.0 {
        winding.1 += step;
    }
}

fn coverage(tile: &PathTile, curves: &[PathCurve], center: (f32, f32), even_odd: bool) -> f32 {
    let mut winding = (tile.backdrop as f32, tile.backdrop as f32);
    let mut weight = (0.0, 0.0);
    let start = tile.curve_start as usize;
    for curve in curves
        .get(start..start + tile.curve_count as usize)
        .unwrap_or_default()
    {
        if curve.p0.x.min(curve.p1.x) >= center.0 + 0.5 {
            break;
        }
        if curve.p0.y < center.1 + 0.5 {
            add_winding(curve, center, &mut winding, &mut weight);
            correct(curve.p0, curve.sign, tile.reference, center, &mut winding);
            correct(curve.p1, -curve.sign, tile.reference, center, &mut winding);
        }
    }
    let weighted = (winding.0 * weight.0 + winding.1 * weight.1).abs()
        / (weight.0 + weight.1).max(1.0 / 65536.0);
    let coverage = weighted.max(winding.0.abs().min(winding.1.abs()));
    if even_odd {
        1.0 - (1.0 - (coverage * 0.5).fract() * 2.0).abs()
    } else {
        coverage.clamp(0.0, 1.0)
    }
}

pub(super) fn paint(path: &PaintedPath, target: &mut Target) {
    let (tiles, curves, paint) = path.parts();
    let mask = &paint.content_mask.bounds;
    let (mask_left, mask_top) = (mask.origin.x.0, mask.origin.y.0);
    let (mask_right, mask_bottom) = (mask_left + mask.size.width.0, mask_top + mask.size.height.0);
    let fill = Fill::new(&paint.color, &paint.bounds, target.ramps);
    let solid = solid(&paint.color);
    let even_odd = paint.even_odd.as_bool();
    for tile in tiles {
        let left = tile.top_left.x.clamp(mask_left, mask_right);
        let top = tile.top_left.y.clamp(mask_top, mask_bottom);
        let right = tile.bottom_right.x.clamp(left, mask_right);
        let bottom = tile.bottom_right.y.clamp(top, mask_bottom);
        let edge = |value: f32| (value - 0.5).ceil() as i32;
        let rect =
            Rect::new(edge(left), edge(top), edge(right), edge(bottom)).intersection(target.clip);
        if rect.is_empty() {
            continue;
        }
        let (box_low, box_high) = (tile.curves_top_left, tile.curves_bottom_right);
        for y in rect.top..rect.bottom {
            let cy = y as f32 + 0.5;
            for x in rect.left..rect.right {
                let cx = x as f32 + 0.5;
                let is_out = cx < box_low.x || cy < box_low.y || cx > box_high.x || cy > box_high.y;
                let color = match solid {
                    Some(color) if is_out => color,
                    _ => {
                        let covered = coverage(tile, curves, (cx, cy), even_odd);
                        if covered == 0.0 {
                            continue;
                        }
                        pixel(fill.at(cx, cy), covered)
                    }
                };
                target.blend(x, y, color);
            }
        }
    }
}
