//! mirin: a row's straight edges taken once give every pixel `at` gives.

use super::*;
use sumi::{Hsla, point, size};

struct Random(u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }

    fn below(&mut self, most: f32) -> f32 {
        (self.next() % 100_000) as f32 / 100_000.0 * most
    }

    fn chance(&mut self, of: u32) -> bool {
        self.next() % 100 < of
    }

    /// Whole pixels, quarters of them (a scale of 1.25 or 1.5), or anywhere.
    fn at(&mut self, most: f32) -> f32 {
        let at = self.below(most);
        match self.next() % 3 {
            0 => at.floor(),
            1 => (at * 4.0).floor() / 4.0,
            _ => at,
        }
    }

    fn bounds(&mut self, most: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(
                ScaledPixels(self.at(600.0) - 20.0),
                ScaledPixels(self.at(400.0) - 20.0),
            ),
            size: size(
                ScaledPixels(self.at(most) + 1.0),
                ScaledPixels(self.at(most) + 1.0),
            ),
        }
    }

    fn corners(&mut self, most: f32, alike: bool) -> Corners<ScaledPixels> {
        let first = ScaledPixels(self.at(most));
        let mut one = || {
            if alike {
                first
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
}

/// As `Window::paint_shadows` makes one, or with every part its own.
fn shadow(random: &mut Random) -> Shadow {
    let caster = random.bounds(300.0);
    let alike = random.chance(70);
    let corner_radii = random.corners(30.0, alike);
    let blur = if random.chance(10) {
        0.0
    } else {
        random.at(30.0)
    };
    let inset = random.chance(10);
    let (shape_bounds, bounds) = if random.chance(70) {
        let offset = point(
            ScaledPixels(random.at(4.0) - 2.0),
            ScaledPixels(random.at(24.0)),
        );
        let shape = (caster + offset).dilate(ScaledPixels(random.at(12.0) - 6.0));
        (shape, shape.dilate(ScaledPixels((blur * 3.0_f32).ceil())))
    } else {
        (random.bounds(300.0), random.bounds(400.0))
    };
    Shadow {
        order: 0,
        blur_radius: ScaledPixels(blur),
        bounds,
        corner_radii,
        content_mask: sumi::ContentMask { bounds },
        color: Hsla {
            h: random.below(1.0),
            s: random.below(1.0),
            l: random.below(1.0),
            a: 0.1 + random.below(0.9),
        },
        shape_bounds,
        shape_corner_radii: if random.chance(70) {
            corner_radii
        } else {
            random.corners(30.0, alike)
        },
        caster_bounds: if inset || random.chance(10) {
            Bounds::default()
        } else {
            caster
        },
        inset: inset.into(),
        pad: 0,
    }
}

#[test]
fn a_shadow_painted_by_rows_is_every_pixel_painted_alone() {
    let mut random = Random(0x5eed_5ad0);
    let (mut pixels, mut flat) = (0_u64, 0_u64);
    for case in 0..400 {
        let shadow = shadow(&mut random);
        let radii = radii_of(&shadow.corner_radii);
        let shape_radii = radii_of(&shadow.shape_corner_radii);
        let blur = shadow.blur_radius.0;
        let prepared = Prepared {
            shadow: &shadow,
            color: rgba(shadow.color),
            blurred: (blur != 0.0)
                .then(|| Blurred::new(parts(&shadow.shape_bounds).1, shape_radii, blur)),
            shape: parts(&shadow.shape_bounds),
            shape_radii,
            radii,
        };
        let rect = Rect::filled(&shadow.bounds).intersection(Rect::new(-40, -40, 1000, 800));
        let mut seen = Vec::new();
        paint_rows(&prepared, rect, hidden(&shadow, radii), |x, y, above| {
            seen.push((x, y, above))
        });
        for (x, y, above) in seen {
            let alone = prepared.at(x as f32 + 0.5, y as f32 + 0.5);
            assert_eq!(above, alone, "case {case} at {x}, {y}: {shadow:?}");
            pixels += 1;
            let c = (
                x as f32 + 0.5 - prepared.shape.0.0 - prepared.shape.1.0 / 2.0,
                y as f32 + 0.5 - prepared.shape.0.1 - prepared.shape.1.1 / 2.0,
            );
            flat += u64::from(
                prepared
                    .blurred
                    .as_ref()
                    .is_some_and(|blurred| blurred.is_flat_row(c) || blurred.is_flat_column(c)),
            );
        }
    }
    assert!(
        pixels > 1_000_000 && flat * 10 > pixels,
        "{flat} of {pixels} pixels on straight edges"
    );
}
