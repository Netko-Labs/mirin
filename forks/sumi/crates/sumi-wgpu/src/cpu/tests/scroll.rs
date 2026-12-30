//! mirin: a scroll copied from the shown buffer paints what painting the
//! frame from nothing does, pixel for pixel.

use super::random::{Random, tile};
use super::{HEIGHT, WIDTH};
use crate::cpu::{Canvas, CpuRenderer};
use sumi::{
    Bounds, ContentMask, Edges, MonochromeSprite, PlatformAtlas, Quad, ScaledPixels, Scene,
    TransformationMatrix, Underline, point, size,
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(width), ScaledPixels(height)),
    }
}

fn quad(bounds: Bounds<ScaledPixels>, mask: Bounds<ScaledPixels>, random: &mut Random) -> Quad {
    let width = |random: &mut Random| {
        ScaledPixels(if random.chance(50) {
            0.0
        } else {
            random.at(3.0)
        })
    };
    Quad {
        order: 0,
        border_style: Default::default(),
        bounds,
        content_mask: ContentMask { bounds: mask },
        background: random.background(),
        border_color: random.color(),
        corner_radii: random.corners(8.0),
        border_widths: Edges {
            top: width(random),
            right: width(random),
            bottom: width(random),
            left: width(random),
        },
    }
}

/// A window with a list in a mask, scrolled down by `scroll`; `changed`
/// recolours one of its rows besides.
fn window(seed: u64, scroll: f32, changed: bool, atlas: &dyn PlatformAtlas) -> Scene {
    let mut random = Random(seed + 1);
    let mut scene = Scene::default();
    let whole = rect(0.0, 0.0, WIDTH as f32, HEIGHT as f32);
    let mask = rect(10.0, 20.0, 120.0, 80.0);
    let mut back = quad(whole, whole, &mut random);
    (back.background, back.corner_radii, back.border_widths) = (
        sumi::hsla(0.6, 0.2, 0.1, 1.0).into(),
        Default::default(),
        Default::default(),
    );
    scene.insert_primitive(back);
    scene.insert_primitive(quad(rect(0.0, 0.0, WIDTH as f32, 16.0), whole, &mut random));
    for row in 0..14 {
        let top = row as f32 * 14.0 - scroll;
        let mut card = quad(
            rect(14.0 + random.at(8.0), top, 90.0, 12.0),
            mask,
            &mut random,
        );
        if changed && row == 5 {
            card.background = random.color().into();
        }
        let inside_card = card.bounds.intersect(&mask);
        scene.insert_primitive(card);
        let (width, height) = (
            3 + (random.next() % 8) as i32,
            3 + (random.next() % 8) as i32,
        );
        let glyph = tile(atlas, seed * 100 + row, width, height, false);
        scene.insert_primitive(MonochromeSprite {
            order: 0,
            animation: Default::default(),
            tile: glyph,
            bounds: rect(20.0, top + 2.0, width as f32, height as f32),
            content_mask: ContentMask {
                bounds: inside_card,
            },
            color: random.color(),
            transformation: TransformationMatrix::unit(),
        });
        scene.insert_primitive(Underline {
            order: 0,
            pad: 0,
            bounds: rect(40.0, top + 10.0, 50.0, 1.0 + random.below(2.0)),
            content_mask: ContentMask { bounds: mask },
            color: random.color(),
            thickness: ScaledPixels(1.0),
            wavy: random.chance(30).into(),
        });
    }
    let mut over = quad(rect(100.0, 30.0, 40.0, 30.0), whole, &mut random);
    over.background = sumi::hsla(0.1, 0.5, 0.5, 0.5).into();
    scene.insert_primitive(over);
    scene.finish();
    scene
}

#[test]
fn a_copied_scroll_is_what_painting_it_whole_is() {
    let (mut moves, mut scrolls) = (0, 0);
    for seed in 0..40 {
        let mut random = Random(seed * 31 + 7);
        let start = random.at(30.0).floor();
        let by = 1.0 + (random.next() % 12) as f32;
        let by = if random.chance(50) {
            by
        } else {
            -by.min(start)
        };
        let changed = random.chance(30);
        scrolls += usize::from(by != 0.0);
        let mut renderer = CpuRenderer::new();
        let atlas = renderer.sprite_atlas().clone();
        let length = (WIDTH * HEIGHT) as usize;
        let (mut shown, mut next, mut fresh) = (vec![0; length], vec![0; length], vec![0; length]);
        let before = window(seed, start, false, &*atlas);
        renderer.frame(&before, WIDTH as u32, HEIGHT as u32);
        let mut into = Canvas::new(&mut shown, WIDTH as usize, WIDTH as u32, HEIGHT as u32);
        renderer.paint(&before, 1, &mut into, None);
        let after = window(seed, start + by, changed, &*atlas);
        renderer.frame(&after, WIDTH as u32, HEIGHT as u32);
        moves += usize::from(renderer.has_moved());
        let mut into = Canvas::new(&mut next, WIDTH as usize, WIDTH as u32, HEIGHT as u32);
        renderer.paint(&after, 2, &mut into, Some((1, &shown)));

        let mut whole = CpuRenderer::new();
        let atlas = whole.sprite_atlas().clone();
        let after = window(seed, start + by, changed, &*atlas);
        whole.frame(&after, WIDTH as u32, HEIGHT as u32);
        let mut into = Canvas::new(&mut fresh, WIDTH as usize, WIDTH as u32, HEIGHT as u32);
        whole.paint(&after, 1, &mut into, None);
        let wrong = next
            .iter()
            .zip(&fresh)
            .position(|(next, fresh)| next != fresh);
        let place = wrong.map(|at| (at as i32 % WIDTH, at as i32 / WIDTH));
        assert_eq!(
            place, None,
            "seed {seed}, scrolled {start} by {by}, changed {changed}"
        );
    }
    assert!(
        moves * 2 >= scrolls,
        "only {moves} of {scrolls} scrolls were copied"
    );
}

#[test]
fn a_frame_no_buffer_took_is_painted_with_the_next() {
    for seed in 0..20 {
        let by = 1.0 + (seed % 7) as f32;
        let mut renderer = CpuRenderer::new();
        let atlas = renderer.sprite_atlas().clone();
        let length = (WIDTH * HEIGHT) as usize;
        let (mut one, mut two, mut fresh) = (vec![0; length], vec![0; length], vec![0; length]);
        let size = (WIDTH as u32, HEIGHT as u32);
        let mut paint = |scene: &Scene, id, into: &mut Vec<u32>, shown: Option<(u64, &[u32])>| {
            renderer.frame(scene, size.0, size.1);
            let mut canvas = Canvas::new(into, WIDTH as usize, size.0, size.1);
            renderer.paint(scene, id, &mut canvas, shown);
        };
        paint(&window(seed, 10.0, false, &*atlas), 1, &mut one, None);
        paint(
            &window(seed, 10.0 + by, false, &*atlas),
            2,
            &mut two,
            Some((1, &one)),
        );
        renderer.frame(&window(seed, 10.0 + by, true, &*atlas), size.0, size.1);
        renderer.not_painted();
        let last = window(seed, 10.0 + by, true, &*atlas);
        renderer.frame(&last, size.0, size.1);
        let mut canvas = Canvas::new(&mut one, WIDTH as usize, size.0, size.1);
        renderer.paint(&last, 1, &mut canvas, Some((2, &two)));

        let mut whole = CpuRenderer::new();
        let atlas = whole.sprite_atlas().clone();
        let last = window(seed, 10.0 + by, true, &*atlas);
        whole.frame(&last, size.0, size.1);
        let mut canvas = Canvas::new(&mut fresh, WIDTH as usize, size.0, size.1);
        whole.paint(&last, 1, &mut canvas, None);
        let wrong = one.iter().zip(&fresh).position(|(one, fresh)| one != fresh);
        let place = wrong.map(|at| (at as i32 % WIDTH, at as i32 / WIDTH));
        assert_eq!(place, None, "seed {seed}, scrolled by {by}");
    }
}
