//! mirin: compare grouped rows with the existing individual sprite path,
//! including layer order, clip changes and retained replay.
use super::*;
use crate::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, ContentMask, Quad, SpriteAnimationId,
    TestAppContext, TileId, TransformationMatrix, point, size,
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
            scene.join_glyphs();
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
            // The clip starts at x=2: only glyphs at its end can be hidden.
            let runs = line
                .paint_operations
                .iter()
                .filter(|op| matches!(op, PaintOperation::Glyphs(..)));
            assert_eq!(runs.count(), usize::from(width > 0.));
            // The last glyph starts at x=42. A clip ending exactly there
            // must keep the individual placement path for hidden ink.
            let grouped = batch
                .paint_operations
                .iter()
                .any(|op| matches!(op, PaintOperation::Glyphs(..)));
            assert_eq!(grouped, width > 40.);
        }
    }
}

#[test]
fn parking_counts_sprites_even_when_a_grid_uses_fewer_operations() {
    let grouped = fresh(As::GridRow, 45., true);
    let individual = fresh(As::Sprites, 45., true);
    assert!(grouped.len() < individual.len());
    let cost: usize = grouped
        .paint_operations
        .iter()
        .map(PaintOperation::parking_cost)
        .sum();
    assert!(cost >= individual.len());
}

#[sumi::test]
fn visible_and_hidden_runs_keep_their_ink_on_copy_and_move(cx: &mut TestAppContext) {
    cx.add_empty_window().draw(
        point(crate::px(0.), crate::px(0.)),
        size(crate::px(80.), crate::px(30.)),
        |window, _| {
            let map = window.copy_masks(0..0, None);
            for how in [As::GridRow, As::Line] {
                for (nested, width) in [(false, 45.), (false, 12.), (true, 45.), (true, 12.)] {
                    let single = fresh(As::Sprites, width, nested);
                    let grouped = fresh(how, width, nested);
                    let has_run = grouped
                        .paint_operations
                        .iter()
                        .any(|op| matches!(op, PaintOperation::Glyphs(..)));
                    assert_eq!(has_run, width == 45. || how == As::Line);
                    same(&single, &grouped);
                    for together in [false, true] {
                        for by in [
                            None,
                            Some(point(ScaledPixels(-14.), ScaledPixels(3.))),
                            Some(point(ScaledPixels(1.), ScaledPixels(0.))),
                            Some(point(ScaledPixels(-100.), ScaledPixels(0.))),
                        ] {
                            let copy = |source: &Scene, offset| {
                                let mut scene = Scene::default();
                                let outer = ContentMask {
                                    bounds: rect(0., 40.),
                                };
                                scene.reach = Some(SceneReach::new(outer, rect(0., 44.)));
                                scene.insert_primitive(quad());
                                scene.replay_placed(
                                    0..source.len(),
                                    source,
                                    Placing {
                                        map: &map,
                                        by: offset,
                                        absorbed: false,
                                    },
                                    together,
                                );
                                scene.insert_primitive(quad());
                                scene.finish();
                                scene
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
            }
            crate::div()
        },
    );
}
