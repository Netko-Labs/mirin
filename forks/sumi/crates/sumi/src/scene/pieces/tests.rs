//! mirin: compare grouped rows with the existing individual sprite path,
//! including layer order, clip changes and retained replay.
use super::super::{GridGlyph, MonochromeSprite, SceneReach};
use super::*;
use crate::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, ContentMask, Quad, SpriteAnimationId,
    TestAppContext, TileId, TransformationMatrix, point, size, window::cover_device,
};

fn rect(x: f32, width: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(2.)),
        size: size(ScaledPixels(width), ScaledPixels(9.)),
    }
}

fn quad() -> Quad {
    Quad {
        bounds: rect(5., 18.),
        content_mask: ContentMask {
            bounds: rect(0., 50.),
        },
        ..Default::default()
    }
}

/// How a layer's glyphs are put in the scene.
#[derive(Clone, Copy, PartialEq)]
enum As {
    Sprites,
    GridRow,
    Line,
}

fn fresh(glyphs: As, width: f32, nested: bool) -> Scene {
    with_mask(glyphs, width, nested, Some(rect(1., 43.)))
}

fn with_mask(how: As, width: f32, nested: bool, own: Option<Bounds<ScaledPixels>>) -> Scene {
    let mut scene = Scene::default();
    let clip = ContentMask {
        bounds: rect(2., width),
    };
    let mut reach = SceneReach::new(clip, rect(0., 28.));
    reach.own = own;
    scene.reach = Some(reach);
    scene.insert_primitive(quad());
    scene.push_layer();
    if nested {
        scene.push_layer();
    }
    let mut glyphs = Vec::new();
    for i in 0..8 {
        glyphs.push(MonochromeSprite {
            order: 0,
            animation: SpriteAnimationId::glyph_variant((i % 4) as u8),
            bounds: rect(i as f32 * 6., 8.),
            content_mask: clip,
            color: crate::white().opacity((i + 1) as f32 / 8.),
            tile: AtlasTile {
                texture_id: AtlasTextureId {
                    index: i % 2,
                    kind: AtlasTextureKind::Monochrome,
                },
                tile_id: TileId(i),
                padding: 0,
                bounds: Default::default(),
            },
            transformation: TransformationMatrix::unit(),
        });
    }
    match how {
        As::GridRow => scene.insert_grid_glyphs(
            clip,
            glyphs
                .iter()
                .enumerate()
                .map(|(index, glyph)| GridGlyph {
                    bounds: glyph.bounds,
                    tile: glyph.tile,
                    color: glyph.color,
                    variant: (index % 4) as u8,
                })
                .collect(),
        ),
        As::Line => {
            for (index, glyph) in glyphs.iter().enumerate() {
                let variant = (index % 4) as u8;
                scene.insert_glyph(glyph.bounds, clip, glyph.tile, glyph.color, variant);
            }
        }
        As::Sprites => {
            for glyph in glyphs {
                scene.insert_primitive(glyph);
            }
        }
    }
    if nested {
        scene.pop_layer();
    }
    scene.insert_primitive(quad());
    scene.pop_layer();
    scene.insert_primitive(quad());
    scene.finish();
    scene
}

fn same(left: &Scene, right: &Scene) {
    assert_eq!(left.describe(), right.describe());
    assert_eq!(left.stacking(), right.stacking());
    let reach = |scene: &Scene| {
        let info = scene.reach.as_ref().unwrap();
        (info.extent, info.left_out, info.pinned)
    };
    assert_eq!(reach(left), reach(right));
    assert_eq!(
        left.monochrome_sprites.len(),
        right.monochrome_sprites.len()
    );
    for (a, b) in left
        .monochrome_sprites
        .iter()
        .zip(&right.monochrome_sprites)
    {
        assert_eq!(a.order, b.order);
        assert_eq!(a.transformation, b.transformation);
        assert_eq!(a.tile, b.tile);
        assert_eq!(a.animation, b.animation);
        assert_eq!(a.bounds, b.bounds);
        assert_eq!(a.content_mask, b.content_mask);
        assert_eq!(a.color, b.color);
    }
}

/// `source` copied between two quads.
fn copied(source: &Scene, placing: Placing, window_cover: ContentMask<ScaledPixels>) -> Scene {
    let mut scene = Scene::default();
    let outer = ContentMask {
        bounds: rect(0., 40.),
    };
    scene.set_window_cover(window_cover);
    scene.reach = Some(SceneReach::new(outer, rect(0., 44.)));
    scene.insert_primitive(quad());
    scene.replay_placed(0..source.len(), source, placing);
    scene.insert_primitive(quad());
    scene.finish();
    scene
}

#[test]
fn rows_share_only_the_clip_order_and_identity_transform() {
    assert!(size_of::<GridGlyph>() < size_of::<MonochromeSprite>());
    for own in [
        None,
        Some(rect(-2., 60.)),
        Some(rect(10., 3.)),
        Some(rect(6.5, 25.)),
    ] {
        for width in [0., 34., 40., 40.5, 45., 90.] {
            let scalar = with_mask(As::Sprites, width, false, own);
            let batch = with_mask(As::GridRow, width, false, own);
            same(&scalar, &batch);
            let line = with_mask(As::Line, width, false, own);
            same(&scalar, &line);
            // Glyphs in a row are one operation, whichever of them show.
            assert!(line.len() <= 4 && batch.len() <= 4);
        }
    }
}

#[test]
fn parking_counts_sprites_even_when_a_grid_uses_fewer_operations() {
    let grouped = fresh(As::GridRow, 45., true);
    let glyphs = grouped.monochrome_sprites.len();
    assert!(grouped.len() < glyphs);
    assert!(grouped.parking_cost(0..grouped.len()) >= glyphs);
}

#[sumi::test]
fn visible_and_hidden_runs_keep_their_ink_on_copy_and_move(cx: &mut TestAppContext) {
    cx.add_empty_window().draw(
        point(crate::px(0.), crate::px(0.)),
        size(crate::px(80.), crate::px(30.)),
        |window, _| {
            let map = window.copy_masks(0..0, None);
            let window_cover = ContentMask {
                bounds: cover_device(window.content_mask().bounds, window.scale_factor()),
            };
            for how in [As::GridRow, As::Line] {
                for (nested, width) in [(false, 45.), (false, 12.), (true, 45.), (true, 12.)] {
                    let single = fresh(As::Sprites, width, nested);
                    let grouped = fresh(how, width, nested);
                    same(&single, &grouped);
                    for by in [
                        None,
                        Some(point(ScaledPixels(-14.), ScaledPixels(3.))),
                        Some(point(ScaledPixels(1.), ScaledPixels(0.))),
                        Some(point(ScaledPixels(-100.), ScaledPixels(0.))),
                    ] {
                        let copy = |source: &Scene, by| {
                            copied(source, map.placing(by, false), window_cover)
                        };
                        let replayed = copy(&grouped, by);
                        // Siblings' retained ranges must remain at their original offsets.
                        assert_eq!(replayed.len(), grouped.len() + 2);
                        let scalar = copy(&single, by);
                        same(&scalar, &replayed);
                        // Hidden glyphs stay in the recording. A stationary
                        // copy, a second move and the move back all keep
                        // the same mask, colour and order as the scalar path.
                        for offset in [None, by, by.map(|d| point(-d.x, -d.y))] {
                            let next = copy(&replayed, offset);
                            assert_eq!(next.len(), replayed.len() + 2);
                            same(&copy(&scalar, offset), &next);
                        }
                    }
                }
            }
            crate::div()
        },
    );
}

/// A row of a color put `by` from its place, not finished.
fn row(color: crate::Hsla, width: f32, by: Option<Point<ScaledPixels>>) -> Scene {
    let offset = by.unwrap_or_default();
    let clip = ContentMask {
        bounds: rect(0., 80.),
    };
    let mut scene = Scene::default();
    scene.reach = Some(SceneReach::new(clip, clip.bounds));
    for bounds in [rect(3., 30.), rect(6., width)] {
        scene.insert_primitive(Quad {
            bounds: bounds + offset,
            content_mask: clip,
            background: color.into(),
            ..Default::default()
        });
    }
    scene
}

#[sumi::test]
fn a_drawing_put_in_another_ones_place_leaves_the_sheet_they_shared(cx: &mut TestAppContext) {
    cx.add_empty_window().draw(
        point(crate::px(0.), crate::px(0.)),
        size(crate::px(80.), crate::px(30.)),
        |window, _| {
            let map = window.copy_masks(0..0, None);
            let cover = ContentMask {
                bounds: rect(0., 80.),
            };
            let copy = |source: &Scene, by| copied(source, map.placing(by, false), cover);
            let finished = |color, width| {
                let mut scene = row(color, width, None);
                scene.finish();
                scene
            };
            let all_fit = |_, _| true;
            let parked = finished(crate::red(), 9.);
            let colors = [crate::blue(), crate::green()];
            for by in [None, Some(point(ScaledPixels(4.), ScaledPixels(0.)))] {
                let mut last = copy(&parked, by);
                let place = 1..1 + parked.len();
                let wider = &mut row(crate::blue(), 10., by);
                assert!(last.fit(place.clone(), wider, 0..2, all_fit).is_none());
                for color in colors {
                    let mut drawn = row(color, 9., by);
                    let fitted = last.fit(place.clone(), &mut drawn, 0..2, all_fit);
                    last.put(fitted, &drawn);
                    let expected = copy(&finished(color, 9.), by);
                    same(&expected, &last);
                    for by in [None, by] {
                        same(&copy(&expected, by), &copy(&last, by));
                    }
                }
                let red = copy(&finished(crate::red(), 9.), by);
                same(&red, &copy(&parked, by));
            }
            crate::div()
        },
    );
}
