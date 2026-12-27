// conventions: >300 lines — one set of dice, primitives and tiles for every random window; split when next touched

use super::*;
use std::borrow::Cow;
use sumi::{
    AtlasKey, AtlasTile, BorderStyle, ContentMask, Corners, DevicePixels, Edges, Hsla, ImageId,
    PathBuilder, PlatformHeadlessRenderer as _, Primitive, RenderImageParams, Scene, Size, point,
    px, size,
};

fn area(left: u32, top: u32, right: u32, bottom: u32) -> Area {
    Area {
        left,
        top,
        right,
        bottom,
    }
}

fn damaged(left: f32, top: f32, right: f32, bottom: f32) -> Damage {
    Damage::Within(Extent {
        left,
        top,
        right,
        bottom,
    })
}

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(x.into(), y.into()),
        size: size(width.into(), height.into()),
    }
}

fn quad(x: f32, color: Hsla) -> Quad {
    Quad {
        bounds: bounds(x, 10.0, 8.0, 8.0),
        content_mask: ContentMask {
            bounds: bounds(0.0, 0.0, 100.0, 100.0),
        },
        background: color.into(),
        ..Default::default()
    }
}

fn compared(old: &[Quad], new: &[Quad]) -> (Range<usize>, Damage) {
    let mut damage = Damage::Nothing;
    (compare(old, new, &mut damage), damage)
}

#[test]
fn only_what_differs_is_written_and_damaged() {
    let old: Vec<_> = (0..6)
        .map(|index| quad(index as f32 * 10.0 + 5.0, sumi::red()))
        .collect();
    assert_eq!(compared(&old, &old).1, Damage::Nothing);

    let mut new = old.clone();
    new[1].background = sumi::blue().into();
    new[2].bounds = bounds(25.0, 30.0, 8.0, 8.0);
    let (written, damage) = compared(&old, &new);
    assert_eq!(written, 1..3);
    assert_eq!(damage, damaged(15.0, 10.0, 33.0, 38.0));

    // One more in the middle: what follows moves in the buffer, not on screen.
    new = old.clone();
    new.insert(3, quad(70.0, sumi::blue()));
    let (written, damage) = compared(&old, &new);
    assert_eq!(written, 3..7);
    assert_eq!(damage, damaged(70.0, 10.0, 78.0, 18.0));

    // Alike and not, across more than one block.
    let many: Vec<_> = (0..100).map(|_| old[0]).collect();
    new = many.clone();
    new[40].background = sumi::blue().into();
    new[90].background = sumi::blue().into();
    assert_eq!(compared(&many, &new).0, 40..91);

    // The last one gone: nothing to write, its place to paint.
    let (written, damage) = compared(&old, &old[..5]);
    assert!(written.is_empty());
    assert_eq!(damage, damaged(55.0, 10.0, 63.0, 18.0));
}

#[test]
fn an_image_is_painted_where_it_missed_frames() {
    let one = damaged(1.0, 1.0, 5.0, 5.0);
    let two = damaged(10.0, 10.0, 12.0, 12.0);
    let mut images = Images::default();
    assert_eq!(images.take(1, one), Damage::Whole);
    assert_eq!(images.take(2, one), Damage::Whole);
    assert_eq!(images.take(2, two), two);
    assert_eq!(images.take(1, two), damaged(1.0, 1.0, 12.0, 12.0));
    assert_eq!(images.take(1, Damage::Nothing), Damage::Nothing);
    images.forget();
    assert_eq!(images.take(1, one), Damage::Whole);
}

#[test]
fn a_painted_area_lies_in_the_image() {
    let within = |damage: Damage| damage.within(20, 10);
    assert_eq!(within(Damage::Whole), None);
    assert_eq!(within(damaged(0.0, 0.0, 90.0, 90.0)), None);
    assert_eq!(within(Damage::Nothing), Some(area(0, 0, 1, 1)));
    let between = damaged(3.5, 2.0, 7.2, 4.0);
    assert_eq!(within(between), Some(area(2, 1, 9, 5)));
    let outside = damaged(50.0, 50.0, 60.0, 60.0);
    assert_eq!(within(outside), Some(area(19, 9, 20, 10)));
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.0 >> 33) as usize % sides
    }

    fn bounds(&mut self) -> Bounds<ScaledPixels> {
        let mut quarter = |sides| self.roll(sides) as f32 / 4.0;
        bounds(
            quarter(480) - 10.0,
            quarter(320) - 10.0,
            quarter(120),
            quarter(120),
        )
    }

    fn color(&mut self) -> Hsla {
        Hsla {
            h: self.roll(100) as f32 / 100.0,
            s: 0.8,
            l: 0.5,
            a: [1.0, 1.0, 0.4][self.roll(3)],
        }
    }

    fn primitive(&mut self, tiles: &[AtlasTile]) -> Primitive {
        let at = self.bounds();
        let content_mask = ContentMask {
            bounds: [bounds(0.0, 0.0, 120.0, 80.0), self.bounds()][self.roll(2)],
        };
        let corner_radii = Corners::all(ScaledPixels::from([0.0, 5.0][self.roll(2)]));
        let color = self.color();
        match self.roll(5) {
            0 => Shadow {
                order: 0,
                blur_radius: 4.0.into(),
                bounds: at.dilate(12.0.into()),
                corner_radii,
                content_mask,
                color,
                shape_bounds: at,
                shape_corner_radii: corner_radii,
                caster_bounds: at,
                inset: false.into(),
                pad: 0,
            }
            .into(),
            1 => Underline {
                order: 0,
                pad: 0,
                bounds: at,
                content_mask,
                color,
                thickness: 2.0.into(),
                wavy: true.into(),
            }
            .into(),
            2 => PolychromeSprite {
                order: 0,
                pad: 0,
                tile: tiles[self.roll(tiles.len())],
                grayscale: false.into(),
                opacity: 1.0,
                bounds: at,
                content_mask,
                corner_radii,
            }
            .into(),
            3 => {
                let mut path = PathBuilder::fill();
                let x = |by: f32| px(at.origin.x.0 + by);
                let y = |by: f32| px(at.origin.y.0 + by);
                path.move_to(point(x(0.0), y(0.0)));
                path.curve_to(point(x(30.0), y(20.0)), point(x(25.0), y(-5.0)));
                path.line_to(point(x(5.0), y(25.0)));
                path.close();
                let mask = ContentMask {
                    bounds: Bounds {
                        origin: point(px(0.0), px(0.0)),
                        size: size(px(120.0), px(80.0)),
                    },
                };
                PaintedPath::new(path.build().unwrap(), 1.0, mask, color.into()).into()
            }
            _ => Quad {
                order: 0,
                border_style: BorderStyle::Solid,
                bounds: at,
                content_mask,
                background: color.into(),
                border_color: sumi::white(),
                corner_radii,
                border_widths: Edges::all(ScaledPixels::from([0.0, 1.5][self.roll(2)])),
            }
            .into(),
        }
    }
}

fn image_key(id: usize) -> AtlasKey {
    AtlasKey::Image(RenderImageParams {
        image_id: ImageId(id),
        frame_index: 0,
    })
}

fn image_tile(
    renderer: &crate::WgpuHeadlessRenderer,
    id: usize,
    shade: u8,
) -> anyhow::Result<AtlasTile> {
    let size = size(DevicePixels(16), DevicePixels(16));
    // Clear at the edges: tiles lie side by side, and a scaled sprite's edge
    // is filtered with whatever its tile's neighbour holds.
    let pixels = (0..16 * 16).flat_map(|pixel| {
        let is_inside = [pixel % 16, pixel / 16]
            .iter()
            .all(|at| (1..15).contains(at));
        match is_inside {
            true => [pixel as u8, shade, 255 - pixel as u8, 255],
            false => [0; 4],
        }
    });
    let mut build = || Ok(Some((size, Cow::Owned(pixels.clone().collect()))));
    let tile = renderer
        .sprite_atlas()
        .get_or_insert_with(image_key(id), &mut build)?;
    tile.ok_or_else(|| anyhow::anyhow!("no tile"))
}

/// Two renderers draw the same frames, one of them whole: a primitive
/// changes, comes, goes or moves in the order from one to the next, and
/// now and then an image is replaced in its place of the atlas.
#[cfg(target_os = "linux")]
#[test]
fn a_window_painted_in_parts_looks_as_one_painted_whole() -> anyhow::Result<()> {
    let mut parts = crate::WgpuHeadlessRenderer::new()?;
    let mut whole = crate::WgpuHeadlessRenderer::new()?;
    whole.paint_whole();
    let image_size = size(DevicePixels(120), DevicePixels(80));
    let mut dice = Dice(7);
    for round in 0..6 {
        let mut tiles = Vec::new();
        for id in 0..3 {
            tiles.push(image_tile(&parts, round * 10 + id, 40)?);
            image_tile(&whole, round * 10 + id, 40)?;
        }
        // Past the quads that bring a depth buffer in later rounds.
        let count = [6, 40, 400][round % 3];
        let mut drawn: Vec<_> = (0..count).map(|_| dice.primitive(&tiles)).collect();
        for frame in 0..60 {
            for _ in 0..dice.roll(3) {
                let at = dice.roll(drawn.len());
                match dice.roll(4) {
                    0 => drawn[at] = dice.primitive(&tiles),
                    1 => drawn.insert(at, dice.primitive(&tiles)),
                    2 if drawn.len() > 1 => drop(drawn.remove(at)),
                    _ => {
                        let other = dice.roll(drawn.len());
                        drawn.swap(at, other);
                    }
                }
            }
            if dice.roll(6) == 0 {
                let id = round * 10 + dice.roll(3);
                for renderer in [&parts, &whole] {
                    renderer.sprite_atlas().remove(&image_key(id));
                    image_tile(renderer, id, frame as u8 * 4)?;
                }
            }
            let mut scene = Scene::default();
            for primitive in &drawn {
                scene.insert_primitive(primitive.clone());
            }
            scene.finish();
            // Unread, so the frames after it do not wait for the GPU.
            if dice.roll(3) > 0 {
                parts.render_scene(&scene, image_size)?;
                continue;
            }
            let expected = whole.render_scene_to_image(&scene, image_size)?;
            let painted = parts.render_scene_to_image(&scene, image_size)?;
            let mut pixels = painted.enumerate_pixels();
            let wrong = pixels.find(|(x, y, pixel)| expected.get_pixel(*x, *y) != *pixel);
            assert!(wrong.is_none(), "round {round}, frame {frame}: {wrong:?}");
        }
    }
    assert_eq!(whole.direct_frames, 0);
    if parts.draws_directly() {
        let directly = parts.direct_frames;
        assert!(directly > 100, "{directly} frames went round wgpu");
    }
    Ok(())
}

/// Two windows that share a device and a queue each draw their own frames,
/// unread ones in between: of other sizes, with more to write than one
/// `vkCmdUpdateBuffer` takes, and with images that go without another in
/// their place. Each looks as one painted whole by wgpu.
#[cfg(target_os = "linux")]
#[test]
fn windows_that_change_size_and_lose_images_look_as_ones_painted_whole() -> anyhow::Result<()> {
    struct Window {
        parts: crate::WgpuHeadlessRenderer,
        whole: crate::WgpuHeadlessRenderer,
        drawn: Vec<Primitive>,
        tiles: Vec<AtlasTile>,
        next_image: usize,
        size: Size<DevicePixels>,
    }
    let mut dice = Dice(std::env::var("DICE").map_or(11, |seed| seed.parse().unwrap()));
    let mut windows = Vec::new();
    for count in [30, 1500] {
        let mut window = Window {
            parts: crate::WgpuHeadlessRenderer::new()?,
            whole: crate::WgpuHeadlessRenderer::new()?,
            drawn: Vec::new(),
            tiles: Vec::new(),
            next_image: 3,
            size: size(DevicePixels(120), DevicePixels(80)),
        };
        window.whole.paint_whole();
        for id in 0..3 {
            window.tiles.push(image_tile(&window.parts, id, 40)?);
            image_tile(&window.whole, id, 40)?;
        }
        window.drawn = (0..count).map(|_| dice.primitive(&window.tiles)).collect();
        windows.push(window);
    }
    for frame in 0..500 {
        let window = &mut windows[dice.roll(2)];
        let Window {
            parts,
            whole,
            drawn,
            tiles,
            ..
        } = window;
        match dice.roll(24) {
            0 => {
                let [width, height] = [100 + dice.roll(40), 60 + dice.roll(40)];
                window.size = size(DevicePixels(width as i32), DevicePixels(height as i32));
            }
            // The frames after it still draw with the tile, as a kept view does.
            1 => {
                let id = window.next_image - 1 - dice.roll(3);
                for renderer in [&*parts, &*whole] {
                    renderer.sprite_atlas().remove(&image_key(id));
                }
            }
            2 => {
                let id = window.next_image;
                window.next_image += 1;
                tiles.push(image_tile(parts, id, frame as u8)?);
                image_tile(whole, id, frame as u8)?;
            }
            3 => {
                for _ in 0..drawn.len() / 2 {
                    let at = dice.roll(drawn.len());
                    drawn[at] = dice.primitive(tiles);
                }
            }
            4 => drawn.truncate(drawn.len() - drawn.len() / 10),
            5 => drawn.extend((0..drawn.len() / 9).map(|_| dice.primitive(tiles))),
            _ => {
                let at = dice.roll(drawn.len());
                drawn[at] = dice.primitive(tiles);
            }
        }
        let mut scene = Scene::default();
        for primitive in &*drawn {
            scene.insert_primitive(primitive.clone());
        }
        scene.finish();
        if dice.roll(4) > 0 {
            parts.render_scene(&scene, window.size)?;
            continue;
        }
        let expected = whole.render_scene_to_image(&scene, window.size)?;
        let painted = parts.render_scene_to_image(&scene, window.size)?;
        let pixels = painted.enumerate_pixels();
        let wrong: Vec<_> = pixels
            .map(|(x, y, pixel)| (x, y, *pixel, *expected.get_pixel(x, y)))
            .filter(|(_, _, painted, expected)| painted != expected)
            .collect();
        let (quads, count) = (scene.quads.len(), wrong.len());
        assert_eq!(
            count,
            0,
            "frame {frame}, {quads} quads: {:?}",
            &wrong[..count.min(6)]
        );
    }
    for window in &windows {
        if window.parts.draws_directly() {
            let directly = window.parts.direct_frames;
            assert!(directly > 100, "{directly} frames went round wgpu");
        }
    }
    Ok(())
}
