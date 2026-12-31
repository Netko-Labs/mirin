//! mirin: scenes of one kind of primitive, at random.

use super::random::{Random, tile};
use super::{HEIGHT, WIDTH};
use sumi::{
    BorderStyle, Bounds, ContentMask, Corners, Edges, MonochromeSprite, PaintedPath, PathBuilder,
    PlatformAtlas, PolychromeSprite, Primitive, Quad, ScaledPixels, Scene, Shadow,
    TransformationMatrix, Underline, point, px, size,
};

#[derive(Clone, Copy, Debug)]
pub(super) enum Kind {
    Quads,
    Shadows,
    Underlines,
    Glyphs,
    Pictures,
    Paths,
}

/// Twelve primitives of `kind`, or `only` the one at that place of them.
pub(super) fn scene(
    kind: Kind,
    seed: u64,
    atlas: &dyn PlatformAtlas,
    only: Option<u64>,
) -> (Scene, Vec<String>) {
    let mut random = Random(seed + 1);
    let (mut scene, mut told) = (Scene::default(), Vec::new());
    for at in 0..12 {
        let (bounds, content_mask) = (random.bounds(), random.mask());
        let primitive: Primitive = match kind {
            Kind::Quads => {
                let width = || ScaledPixels(0.0);
                let mut widths = Edges {
                    top: width(),
                    right: width(),
                    bottom: width(),
                    left: width(),
                };
                if random.chance(60) {
                    let mut one = || {
                        if random.chance(30) {
                            ScaledPixels(0.0)
                        } else {
                            ScaledPixels(random.at(6.0))
                        }
                    };
                    widths = Edges {
                        top: one(),
                        right: one(),
                        bottom: one(),
                        left: one(),
                    };
                }
                let border_style = if random.chance(20) {
                    BorderStyle::Dashed
                } else {
                    BorderStyle::Solid
                };
                Quad {
                    order: 0,
                    border_style,
                    bounds,
                    content_mask,
                    background: random.background(),
                    border_color: random.color(),
                    corner_radii: random.corners(20.0),
                    border_widths: widths,
                }
                .into()
            }
            Kind::Shadows => {
                let inset = random.chance(30);
                let caster = if random.chance(50) {
                    random.bounds()
                } else {
                    Bounds::default()
                };
                Shadow {
                    order: 0,
                    blur_radius: ScaledPixels(if random.chance(20) {
                        0.0
                    } else {
                        random.below(12.0)
                    }),
                    bounds,
                    corner_radii: random.corners(12.0),
                    content_mask,
                    color: random.color(),
                    shape_bounds: random.bounds(),
                    shape_corner_radii: random.corners(12.0),
                    caster_bounds: if inset { Bounds::default() } else { caster },
                    inset: inset.into(),
                    pad: 0,
                }
                .into()
            }
            Kind::Underlines => Underline {
                order: 0,
                pad: 0,
                bounds: Bounds {
                    size: size(bounds.size.width, ScaledPixels(1.0 + random.below(6.0))),
                    ..bounds
                },
                content_mask,
                color: random.color(),
                thickness: ScaledPixels(0.5 + random.below(3.0)),
                wavy: random.chance(50).into(),
            }
            .into(),
            Kind::Glyphs => {
                let (width, height) = (
                    3 + (random.next() % 30) as i32,
                    3 + (random.next() % 30) as i32,
                );
                let tile = tile(atlas, seed * 100 + at, width, height, false);
                let at_tile = random.chance(70);
                let (x, y) = (
                    random.at(WIDTH as f32).floor(),
                    random.at(HEIGHT as f32).floor(),
                );
                let (w, h) = if at_tile {
                    (width as f32, height as f32)
                } else {
                    (random.at(40.0) + 1.0, random.at(40.0) + 1.0)
                };
                let mut transformation = TransformationMatrix::unit();
                if random.chance(15) {
                    let turn = random.below(6.0);
                    transformation.rotation_scale =
                        [[turn.cos(), -turn.sin()], [turn.sin(), turn.cos()]];
                    transformation.translation = [random.below(40.0), random.below(40.0)];
                }
                MonochromeSprite {
                    order: 0,
                    animation: Default::default(),
                    tile,
                    bounds: Bounds {
                        origin: point(ScaledPixels(x), ScaledPixels(y)),
                        size: size(ScaledPixels(w), ScaledPixels(h)),
                    },
                    content_mask,
                    color: random.color(),
                    transformation,
                }
                .into()
            }
            Kind::Pictures => {
                let (width, height) = (
                    2 + (random.next() % 40) as i32,
                    2 + (random.next() % 40) as i32,
                );
                let tile = tile(atlas, seed * 100 + at, width, height, true);
                let at_tile = random.chance(60);
                let (x, y) = (
                    random.at(WIDTH as f32).floor(),
                    random.at(HEIGHT as f32).floor(),
                );
                let (w, h) = if at_tile {
                    (width as f32, height as f32)
                } else {
                    (random.at(60.0) + 1.0, random.at(60.0) + 1.0)
                };
                PolychromeSprite {
                    order: 0,
                    pad: 0,
                    tile,
                    grayscale: random.chance(20).into(),
                    opacity: if random.chance(50) {
                        1.0
                    } else {
                        random.below(1.0)
                    },
                    bounds: Bounds {
                        origin: point(ScaledPixels(x), ScaledPixels(y)),
                        size: size(ScaledPixels(w), ScaledPixels(h)),
                    },
                    content_mask,
                    corner_radii: if random.chance(60) {
                        Corners::default()
                    } else {
                        random.corners(15.0)
                    },
                }
                .into()
            }
            Kind::Paths => {
                let mut builder = PathBuilder::fill();
                let mut corner = || {
                    point(
                        px(random.below(WIDTH as f32)),
                        px(random.below(HEIGHT as f32)),
                    )
                };
                builder.move_to(corner());
                for _ in 0..4 {
                    let (to, ctrl) = (corner(), corner());
                    builder.curve_to(to, ctrl);
                    builder.line_to(corner());
                }
                builder.close();
                let Ok(path) = builder.build() else {
                    told.push(String::new());
                    continue;
                };
                let mask = ContentMask {
                    bounds: content_mask.bounds.map(|value| px(value.0)),
                };
                PaintedPath::new(path, 1.0, mask, random.background()).into()
            }
        };
        told.push(describe(&primitive));
        if only.is_none_or(|only| only == at) {
            scene.insert_primitive(primitive);
        }
    }
    scene.finish();
    (scene, told)
}

fn describe(primitive: &Primitive) -> String {
    match primitive {
        Primitive::Quad(quad) => format!("{quad:?}"),
        Primitive::Shadow(shadow) => format!("{shadow:?}"),
        Primitive::Underline(underline) => format!("{underline:?}"),
        Primitive::MonochromeSprite(sprite) => format!("{sprite:?}"),
        Primitive::PolychromeSprite(sprite) => format!("{sprite:?}"),
        Primitive::Path(path) => format!("{path:?}"),
        _ => String::new(),
    }
}
