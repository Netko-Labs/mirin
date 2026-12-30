//! mirin: the processor's pictures held to the GPU's (`shaders.wgsl` run by
//! whatever Vulkan driver the tests get: Mesa's lavapipe without a GPU).
//! Random scenes of each kind of primitive, painted by both.

use super::{Canvas, CpuRenderer};
use crate::WgpuHeadlessRenderer;
use std::borrow::Cow;
use std::sync::Arc;
use sumi::{
    AtlasKey, AtlasTile, Background, BorderStyle, Bounds, ContentMask, Corners, DevicePixels, Edges, Hsla, ImageId,
    MonochromeSprite, PaintedPath, Primitive, PathBuilder, PlatformAtlas, PlatformHeadlessRenderer, PolychromeSprite, Quad,
    RenderImageParams, RenderSvgParams, ScaledPixels, Scene, Shadow, Size, TransformationMatrix, Underline, point,
    px, size,
};

const WIDTH: i32 = 160;
const HEIGHT: i32 = 120;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }

    fn below(&mut self, most: f32) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0 * most
    }

    fn chance(&mut self, of: u32) -> bool {
        self.next() % 100 < of
    }

    /// Whole pixels, or anywhere in them.
    fn at(&mut self, most: f32) -> f32 {
        let at = self.below(most);
        if self.chance(50) { at.floor() } else { at }
    }

    fn color(&mut self) -> Hsla {
        let alpha = if self.chance(50) { 1.0 } else { self.below(1.0) };
        sumi::hsla(self.below(1.0), self.below(1.0), self.below(1.0), alpha)
    }

    fn bounds(&mut self) -> Bounds<ScaledPixels> {
        let (x, y) = (self.at(WIDTH as f32) - 10.0, self.at(HEIGHT as f32) - 10.0);
        let (width, height) = (self.at(80.0) + 1.0, self.at(60.0) + 1.0);
        Bounds { origin: point(ScaledPixels(x), ScaledPixels(y)), size: size(ScaledPixels(width), ScaledPixels(height)) }
    }

    fn mask(&mut self) -> ContentMask<ScaledPixels> {
        if self.chance(70) {
            let whole = size(ScaledPixels(WIDTH as f32), ScaledPixels(HEIGHT as f32));
            return ContentMask { bounds: Bounds { origin: point(ScaledPixels(0.0), ScaledPixels(0.0)), size: whole } };
        }
        ContentMask { bounds: self.bounds() }
    }

    fn corners(&mut self, most: f32) -> Corners<ScaledPixels> {
        let mut one = || if self.chance(30) { ScaledPixels(0.0) } else { ScaledPixels(self.at(most)) };
        Corners { top_left: one(), top_right: one(), bottom_right: one(), bottom_left: one() }
    }

    fn background(&mut self) -> Background {
        match self.next() % 6 {
            0 => sumi::linear_gradient(
                self.below(360.0),
                sumi::linear_color_stop(self.color(), self.below(0.5)),
                sumi::linear_color_stop(self.color(), 0.5 + self.below(0.5)),
            ),
            1 => sumi::pattern_slash(self.color(), 1.0 + self.below(4.0), 1.0 + self.below(4.0)),
            _ => self.color().into(),
        }
    }
}

/// A tile of random pixels in `atlas`, the same for the same `seed`.
fn tile(atlas: &dyn PlatformAtlas, seed: u64, width: i32, height: i32, color: bool) -> AtlasTile {
    let mut random = Random(seed * 7919 + 1);
    let bytes: Vec<u8> = (0..width * height * if color { 4 } else { 1 }).map(|_| random.next() as u8).collect();
    let key = if color {
        AtlasKey::Image(RenderImageParams { image_id: ImageId(seed as usize), frame_index: 0 })
    } else {
        AtlasKey::Svg(RenderSvgParams { path: format!("{seed}").into(), size: Size { width: DevicePixels(width), height: DevicePixels(height) } })
    };
    let size = Size { width: DevicePixels(width), height: DevicePixels(height) };
    let mut build = || Ok(Some((size, Cow::Owned(bytes.clone()))));
    atlas.get_or_insert_with(key, &mut build).expect("the atlas takes it").expect("a tile")
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Quads,
    Shadows,
    Underlines,
    Glyphs,
    Pictures,
    Paths,
}

/// Twelve primitives of `kind`, or `only` the one at that place of them.
fn scene(kind: Kind, seed: u64, atlas: &dyn PlatformAtlas, only: Option<u64>) -> (Scene, Vec<String>) {
    let mut random = Random(seed + 1);
    let (mut scene, mut told) = (Scene::default(), Vec::new());
    for at in 0..12 {
        let (bounds, content_mask) = (random.bounds(), random.mask());
        let primitive: Primitive = match kind {
            Kind::Quads => {
                let width = || ScaledPixels(0.0);
                let mut widths = Edges { top: width(), right: width(), bottom: width(), left: width() };
                if random.chance(60) {
                    let mut one = || if random.chance(30) { ScaledPixels(0.0) } else { ScaledPixels(random.at(6.0)) };
                    widths = Edges { top: one(), right: one(), bottom: one(), left: one() };
                }
                let border_style = if random.chance(20) { BorderStyle::Dashed } else { BorderStyle::Solid };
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
                let caster = if random.chance(50) { random.bounds() } else { Bounds::default() };
                Shadow {
                    order: 0,
                    blur_radius: ScaledPixels(if random.chance(20) { 0.0 } else { random.below(12.0) }),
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
                bounds: Bounds { size: size(bounds.size.width, ScaledPixels(1.0 + random.below(6.0))), ..bounds },
                content_mask,
                color: random.color(),
                thickness: ScaledPixels(0.5 + random.below(3.0)),
                wavy: random.chance(50).into(),
            }
            .into(),
            Kind::Glyphs => {
                let (width, height) = (3 + (random.next() % 30) as i32, 3 + (random.next() % 30) as i32);
                let tile = tile(atlas, seed * 100 + at, width, height, false);
                let at_tile = random.chance(70);
                let (x, y) = (random.at(WIDTH as f32).floor(), random.at(HEIGHT as f32).floor());
                let (w, h) = if at_tile { (width as f32, height as f32) } else { (random.at(40.0) + 1.0, random.at(40.0) + 1.0) };
                let mut transformation = TransformationMatrix::unit();
                if random.chance(15) {
                    let turn = random.below(6.0);
                    transformation.rotation_scale = [[turn.cos(), -turn.sin()], [turn.sin(), turn.cos()]];
                    transformation.translation = [random.below(40.0), random.below(40.0)];
                }
                MonochromeSprite {
                    order: 0,
                    animation: Default::default(),
                    tile,
                    bounds: Bounds { origin: point(ScaledPixels(x), ScaledPixels(y)), size: size(ScaledPixels(w), ScaledPixels(h)) },
                    content_mask,
                    color: random.color(),
                    transformation,
                }
                .into()
            }
            Kind::Pictures => {
                let (width, height) = (2 + (random.next() % 40) as i32, 2 + (random.next() % 40) as i32);
                let tile = tile(atlas, seed * 100 + at, width, height, true);
                let at_tile = random.chance(60);
                let (x, y) = (random.at(WIDTH as f32).floor(), random.at(HEIGHT as f32).floor());
                let (w, h) = if at_tile { (width as f32, height as f32) } else { (random.at(60.0) + 1.0, random.at(60.0) + 1.0) };
                PolychromeSprite {
                    order: 0,
                    pad: 0,
                    tile,
                    grayscale: random.chance(20).into(),
                    opacity: if random.chance(50) { 1.0 } else { random.below(1.0) },
                    bounds: Bounds { origin: point(ScaledPixels(x), ScaledPixels(y)), size: size(ScaledPixels(w), ScaledPixels(h)) },
                    content_mask,
                    corner_radii: if random.chance(60) { Corners::default() } else { random.corners(15.0) },
                }
                .into()
            }
            Kind::Paths => {
                let mut builder = PathBuilder::fill();
                let mut corner = || point(px(random.below(WIDTH as f32)), px(random.below(HEIGHT as f32)));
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
                let mask = ContentMask { bounds: content_mask.bounds.map(|value| px(value.0)) };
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

type Picture = Vec<[u8; 3]>;

/// The processor's picture, over black as the GPU's is: red, green, blue.
/// `renderer` is kept from picture to picture as the GPU's is, so that both
/// atlases hold the same tiles side by side: the GPU samples across a mono
/// sprite's edge into its neighbours.
fn painted(renderer: &mut CpuRenderer, kind: Kind, seed: u64, only: Option<u64>) -> (Picture, Vec<String>) {
    renderer.forget();
    let atlas: Arc<dyn PlatformAtlas> = renderer.sprite_atlas().clone();
    let (scene, told) = scene(kind, seed, &*atlas, only);
    let mut pixels = vec![0u32; (WIDTH * HEIGHT) as usize];
    renderer.frame(&scene, WIDTH as u32, HEIGHT as u32);
    renderer.paint(&scene, 1, &mut Canvas::new(&mut pixels, WIDTH as usize, WIDTH as u32, HEIGHT as u32), None);
    (pixels.iter().map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]).collect(), told)
}

fn rendered(renderer: &mut WgpuHeadlessRenderer, kind: Kind, seed: u64, only: Option<u64>) -> Picture {
    let atlas = renderer.sprite_atlas();
    let image = renderer
        .render_scene_to_image(&scene(kind, seed, &*atlas, only).0, Size { width: DevicePixels(WIDTH), height: DevicePixels(HEIGHT) })
        .expect("the GPU renders it");
    image.pixels().map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]]).collect()
}

/// How many channels differ by more than `allowed`, the largest difference and where.
fn compare(cpu: &Picture, gpu: &Picture, allowed: u8) -> (usize, u8, (i32, i32)) {
    let (mut over, mut largest, mut place) = (0, 0, (0, 0));
    for (at, (cpu, gpu)) in cpu.iter().zip(gpu).enumerate() {
        for channel in 0..3 {
            let off = cpu[channel].abs_diff(gpu[channel]);
            over += usize::from(off > allowed);
            if off > largest {
                (largest, place) = (off, (at as i32 % WIDTH, at as i32 / WIDTH));
            }
        }
    }
    (over, largest, place)
}

const KINDS: [(Kind, u8); 6] = [
    (Kind::Quads, 2),
    (Kind::Shadows, 2),
    (Kind::Underlines, 2),
    (Kind::Glyphs, 2),
    (Kind::Pictures, 2),
    (Kind::Paths, 2),
];

#[test]
fn the_processor_paints_as_the_gpu_does() {
    let Ok(mut renderer) = WgpuHeadlessRenderer::new() else {
        eprintln!("no Vulkan device: nothing to compare with");
        return;
    };
    let mut processor = CpuRenderer::new();
    let mut report = Vec::new();
    for (kind, allowed) in KINDS {
        let (mut over, mut largest, mut place) = (0, 0, (0, (0, 0)));
        for seed in 0..24 {
            let (cpu, _) = painted(&mut processor, kind, seed, None);
            let (off, most, at) = compare(&cpu, &rendered(&mut renderer, kind, seed, None), allowed);
            over += off;
            if most > largest {
                (largest, place) = (most, (seed, at));
            }
        }
        report.push(format!("{kind:?}: {over} channels over {allowed}, largest {largest} at {place:?}"));
    }
    eprintln!("{}", report.join("\n"));
    assert!(report.iter().all(|line| line.contains(": 0 channels")), "{}", report.join("\n"));
}

/// The primitives that differ most painted alone, to find out why.
#[test]
#[ignore]
fn worst_alone() {
    let mut renderer = WgpuHeadlessRenderer::new().expect("a Vulkan device");
    let mut processor = CpuRenderer::new();
    for (kind, allowed) in KINDS {
        let mut worst = Vec::new();
        for seed in 0..24 {
            for only in 0..12 {
                let (cpu, told) = painted(&mut processor, kind, seed, Some(only));
                let gpu = rendered(&mut renderer, kind, seed, Some(only));
                let (over, largest, at) = compare(&cpu, &gpu, allowed);
                if over > 0 {
                    let near = |picture: &Picture| {
                        let row = |y: i32| -> Vec<[u8; 3]> {
                            (at.0 - 2..=at.0 + 2).map(|x| picture[(y.clamp(0, HEIGHT - 1) * WIDTH + x.clamp(0, WIDTH - 1)) as usize]).collect()
                        };
                        format!("{:?}", (at.1 - 1..=at.1 + 1).map(row).collect::<Vec<_>>())
                    };
                    let told = format!("{}\n  cpu {}\n  gpu {}", told[only as usize], near(&cpu), near(&gpu));
                    worst.push((largest, over, seed, only, at, told));
                }
            }
        }
        worst.sort_by(|a, b| b.0.cmp(&a.0));
        eprintln!("== {kind:?}: {} primitives over", worst.len());
        for (largest, over, seed, only, at, told) in worst.iter().take(4) {
            eprintln!("{largest} ({over} ch) seed {seed} #{only} at {at:?}: {told}");
        }
    }
}

