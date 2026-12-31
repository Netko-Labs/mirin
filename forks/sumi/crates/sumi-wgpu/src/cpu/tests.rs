//! mirin: the processor's pictures held to the GPU's (`shaders.wgsl` run by
//! whatever Vulkan driver the tests get: Mesa's lavapipe without a GPU).
//! Random scenes of each kind of primitive, painted by both.

mod random;
mod scenes;
mod scroll;

use super::{Canvas, CpuRenderer};
use crate::WgpuHeadlessRenderer;
use scenes::{Kind, scene};
use std::sync::Arc;
use sumi::{DevicePixels, PlatformAtlas, PlatformHeadlessRenderer, Size};

const WIDTH: i32 = 160;
const HEIGHT: i32 = 120;

type Picture = Vec<[u8; 3]>;

/// The processor's picture, over black as the GPU's is: red, green, blue.
/// `renderer` is kept from picture to picture as the GPU's is, so that both
/// atlases hold the same tiles side by side: the GPU samples across a mono
/// sprite's edge into its neighbours.
fn painted(
    renderer: &mut CpuRenderer,
    kind: Kind,
    seed: u64,
    only: Option<u64>,
) -> (Picture, Vec<String>) {
    renderer.forget();
    let atlas: Arc<dyn PlatformAtlas> = renderer.sprite_atlas().clone();
    let (scene, told) = scene(kind, seed, &*atlas, only);
    let mut pixels = vec![0u32; (WIDTH * HEIGHT) as usize];
    renderer.frame(&scene, WIDTH as u32, HEIGHT as u32);
    renderer.paint(
        &scene,
        1,
        &mut Canvas::new(&mut pixels, WIDTH as usize, WIDTH as u32, HEIGHT as u32),
        None,
    );
    (
        pixels
            .iter()
            .map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8])
            .collect(),
        told,
    )
}

fn rendered(
    renderer: &mut WgpuHeadlessRenderer,
    kind: Kind,
    seed: u64,
    only: Option<u64>,
) -> Picture {
    let atlas = renderer.sprite_atlas();
    let image = renderer
        .render_scene_to_image(
            &scene(kind, seed, &*atlas, only).0,
            Size {
                width: DevicePixels(WIDTH),
                height: DevicePixels(HEIGHT),
            },
        )
        .expect("the GPU renders it");
    image
        .pixels()
        .map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]])
        .collect()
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

/// How far a channel may be from the GPU's. Glyphs drawn at another size
/// than their tile's look their sampled coverage up as a byte, the GPU as a
/// float; translucent paths over each other add one level of rounding each.
const KINDS: [(Kind, u8); 6] = [
    (Kind::Quads, 2),
    (Kind::Shadows, 2),
    (Kind::Underlines, 2),
    (Kind::Glyphs, 3),
    (Kind::Pictures, 2),
    (Kind::Paths, 3),
];

#[test]
fn the_processor_paints_as_the_gpu_does() {
    let Ok(mut renderer) = WgpuHeadlessRenderer::new() else {
        eprintln!("no Vulkan device: nothing to compare with");
        return;
    };
    // The limits are lavapipe's; a GPU's rasterizer differs by more (an RTX:
    // quads 16, paths 37) on the GPU path as much as here.
    if !renderer.is_software() {
        eprintln!("a hardware Vulkan device: pin lavapipe (VK_DRIVER_FILES) to compare");
        return;
    }
    let mut processor = CpuRenderer::new();
    let mut report = Vec::new();
    for (kind, allowed) in KINDS {
        let (mut over, mut largest, mut place) = (0, 0, (0, (0, 0)));
        for seed in 0..24 {
            let (cpu, _) = painted(&mut processor, kind, seed, None);
            let (off, most, at) =
                compare(&cpu, &rendered(&mut renderer, kind, seed, None), allowed);
            over += off;
            if most > largest {
                (largest, place) = (most, (seed, at));
            }
        }
        report.push(format!(
            "{kind:?}: {over} channels over {allowed}, largest {largest} at {place:?}"
        ));
    }
    eprintln!("{}", report.join("\n"));
    assert!(
        report.iter().all(|line| line.contains(": 0 channels")),
        "{}",
        report.join("\n")
    );
}

#[test]
fn a_processor_without_avx2_paints_the_same() {
    let (mut chosen, mut baseline) = (CpuRenderer::new(), CpuRenderer::new().with_baseline_loops());
    for (kind, _) in KINDS {
        for seed in 0..24 {
            let same = painted(&mut chosen, kind, seed, None).0
                == painted(&mut baseline, kind, seed, None).0;
            assert!(same, "{kind:?}, seed {seed}");
        }
    }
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
                            (at.0 - 2..=at.0 + 2)
                                .map(|x| {
                                    picture[(y.clamp(0, HEIGHT - 1) * WIDTH + x.clamp(0, WIDTH - 1))
                                        as usize]
                                })
                                .collect()
                        };
                        format!("{:?}", (at.1 - 1..=at.1 + 1).map(row).collect::<Vec<_>>())
                    };
                    let told = format!(
                        "{}\n  cpu {}\n  gpu {}",
                        told[only as usize],
                        near(&cpu),
                        near(&gpu)
                    );
                    worst.push((largest, over, seed, only, at, told));
                }
            }
        }
        worst.sort_by_key(|worst| std::cmp::Reverse(worst.0));
        eprintln!("== {kind:?}: {} primitives over", worst.len());
        for (largest, over, seed, only, at, told) in worst.iter().take(4) {
            eprintln!("{largest} ({over} ch) seed {seed} #{only} at {at:?}: {told}");
        }
    }
}

/// Every pixel of `renderer`'s picture of a random scene, from a buffer of garbage.
fn raw(renderer: &mut CpuRenderer, kind: Kind, seed: u64) -> Vec<u32> {
    renderer.forget();
    let atlas: Arc<dyn PlatformAtlas> = renderer.sprite_atlas().clone();
    let (scene, _) = scene(kind, seed, &*atlas, None);
    let mut pixels = vec![0x5a5a_5a5a; (WIDTH * HEIGHT) as usize];
    renderer.frame(&scene, WIDTH as u32, HEIGHT as u32);
    let mut canvas = Canvas::new(&mut pixels, WIDTH as usize, WIDTH as u32, HEIGHT as u32);
    renderer.paint(&scene, 1, &mut canvas, None);
    pixels
}

#[test]
fn an_opaque_window_paints_what_xrgb_showed_at_alpha_255() {
    let (mut clear, mut opaque) = (CpuRenderer::new(), CpuRenderer::new());
    opaque.set_opaque(true);
    for (kind, _) in KINDS {
        for seed in 0..8 {
            let (under, over) = (raw(&mut clear, kind, seed), raw(&mut opaque, kind, seed));
            for (at, (clear, opaque)) in under.iter().zip(&over).enumerate() {
                assert_eq!(opaque >> 24, 255, "{kind:?}, seed {seed}, pixel {at}");
                assert_eq!(
                    clear & 0xff_ffff,
                    opaque & 0xff_ffff,
                    "{kind:?}, seed {seed}, pixel {at}"
                );
            }
        }
    }
}

#[test]
fn a_window_turned_clear_copies_nothing_from_its_opaque_buffer() {
    let mut renderer = CpuRenderer::new();
    renderer.set_opaque(true);
    let scene = sumi::Scene::default();
    let size = (WIDTH * HEIGHT) as usize;
    let (mut first, mut second) = (vec![0u32; size], vec![0x5a5a_5a5a; size]);
    renderer.frame(&scene, WIDTH as u32, HEIGHT as u32);
    renderer.paint(
        &scene,
        1,
        &mut Canvas::new(&mut first, WIDTH as usize, WIDTH as u32, HEIGHT as u32),
        None,
    );
    assert!(first.iter().all(|&pixel| pixel == 0xff00_0000));
    renderer.set_opaque(false);
    renderer.frame(&scene, WIDTH as u32, HEIGHT as u32);
    let mut canvas = Canvas::new(&mut second, WIDTH as usize, WIDTH as u32, HEIGHT as u32);
    renderer.paint(&scene, 2, &mut canvas, Some((1, &first)));
    assert!(
        second.iter().all(|&pixel| pixel == 0),
        "glass shows through a clear window"
    );
}
