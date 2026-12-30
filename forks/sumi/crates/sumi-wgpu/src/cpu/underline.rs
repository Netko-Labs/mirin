//! mirin: underlines as `fs_underline` paints them.

use super::color::{pixel, rgba, shown};
use super::painter::Target;
use sumi::Underline;

const PI: f32 = 3.141_592_6;

pub(super) fn paint(underline: &Underline, target: &mut Target) {
    let rect = shown(
        &underline.bounds,
        &underline.content_mask.bounds,
        target.clip,
    );
    if rect.is_empty() {
        return;
    }
    let color = rgba(underline.color);
    if !underline.wavy.as_bool() {
        let color = pixel(color, color[3]);
        for y in rect.top..rect.bottom {
            target
                .rows
                .paint(target.canvas.row(y, rect.left, rect.right), color);
        }
        return;
    }
    let bounds = &underline.bounds;
    let (left, top, height) = (bounds.origin.x.0, bounds.origin.y.0, bounds.size.height.0);
    let thickness = underline.thickness.0;
    let frequency = PI * 2.0 * thickness / height;
    let amplitude = thickness * 0.8 / height;
    for y in rect.top..rect.bottom {
        let st_y = (y as f32 + 0.5 - top) / height - 0.5;
        for x in rect.left..rect.right {
            let st_x = (x as f32 + 0.5 - left) / height;
            let sine = (st_x * frequency).sin() * amplitude;
            let slope = (st_x * frequency).cos() * amplitude * frequency;
            let distance = (st_y - sine) / (1.0 + slope * slope).sqrt() * height;
            let outside = (distance - thickness * 0.5).max(-(distance + thickness * 0.5));
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            target.blend(x, y, pixel(color, alpha * color[3]));
        }
    }
}
