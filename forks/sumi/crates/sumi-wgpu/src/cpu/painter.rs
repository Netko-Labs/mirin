//! mirin: a scene painted in one rectangle of a canvas, in the order the
//! GPU draws it.

use super::atlas::Locked;
use super::color::{Contrast, shown};
use super::fill::Ramps;
use super::pixels::{Canvas, Rows};
use super::region::Rect;
use super::stamp::Stamps;
use super::{path, shadow, sprite, stamp, underline};
use sumi::{PrimitiveBatch, Quad, Scene};

/// Where a primitive is painted, and what it is painted with.
pub(super) struct Target<'a, 'b> {
    pub(super) canvas: &'a mut Canvas<'b>,
    pub(super) rows: Rows,
    /// The pixels being painted now.
    pub(super) clip: Rect,
    pub(super) ramps: &'a mut Ramps,
    pub(super) contrast: &'a mut Contrast,
    pub(super) atlas: &'a Locked<'a>,
    /// Pixels of a row, for loops that need a row of their own.
    pub(super) scratch: &'a mut Vec<u32>,
    pub(super) coverage: &'a mut Vec<u8>,
    pub(super) stamps: &'a mut Stamps,
    /// What the clip starts as (`CpuRenderer::set_opaque`).
    pub(super) ground: u32,
}

impl Target<'_, '_> {
    /// One pixel, `0xAARRGGBB` times its alpha, over what is at `x`, `y`.
    #[inline]
    pub(super) fn blend(&mut self, x: i32, y: i32, above: u32) {
        if above == 0 {
            return;
        }
        let pixel = &mut self.canvas.row(y, x, x + 1)[0];
        *pixel = over_one(*pixel, above);
    }
}

/// `above` over `below`, both times their alpha.
#[inline]
pub(super) fn over_one(below: u32, above: u32) -> u32 {
    let keeps = 255 - (above >> 24);
    if keeps == 0 {
        return above;
    }
    let mut out = 0;
    for shift in [0, 8, 16, 24] {
        let part = (below >> shift & 0xff) * keeps + 128;
        let part = (part + (part >> 8)) >> 8;
        out |= ((above >> shift & 0xff) + part).min(255) << shift;
    }
    out
}

/// A quad with neither corners nor borders.
pub(super) fn is_plain(quad: &Quad) -> bool {
    let corners = &quad.corner_radii;
    let widths = &quad.border_widths;
    [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ]
    .iter()
    .chain(&[widths.top, widths.right, widths.bottom, widths.left])
    .all(|length| length.0 == 0.0)
}

/// An opaque rectangle of one colour, which hides what is under it.
fn hides(quad: &Quad) -> bool {
    is_plain(quad) && super::fill::solid(&quad.background).is_some_and(|pixel| pixel >> 24 == 255)
}

/// Paints `scene` within `target.clip`, which starts as `target.ground`.
pub(super) fn paint(scene: &Scene, target: &mut Target) {
    let clip = target.clip;
    // The topmost opaque quad that covers all of it: what is under it never shows.
    let mut from = 0;
    let covers = |quad: &&Quad| shown(&quad.bounds, &quad.content_mask.bounds, clip) == clip;
    if let Some(quad) = scene
        .quads
        .iter()
        .rev()
        .find(|quad| covers(quad) && hides(quad))
    {
        from = quad.order;
    }
    if from == 0 {
        for y in clip.top..clip.bottom {
            target
                .rows
                .fill(target.canvas.row(y, clip.left, clip.right), target.ground);
        }
    }
    for batch in scene.batches() {
        match batch {
            PrimitiveBatch::Shadows(range) => {
                for shadow in &scene.shadows[range] {
                    if shadow.order >= from {
                        shadow::paint(shadow, target);
                    }
                }
            }
            PrimitiveBatch::Quads(range) => {
                for quad in &scene.quads[range] {
                    if quad.order >= from {
                        stamp::paint(quad, target);
                    }
                }
            }
            PrimitiveBatch::Paths(range) => {
                for path in &scene.paths[range] {
                    if path.order() >= from {
                        path::paint(path, target);
                    }
                }
            }
            PrimitiveBatch::Underlines(range) => {
                for underline in &scene.underlines[range] {
                    if underline.order >= from {
                        underline::paint(underline, target);
                    }
                }
            }
            PrimitiveBatch::MonochromeSprites { range, .. } => {
                for sprite in &scene.monochrome_sprites[range] {
                    if sprite.order >= from {
                        sprite::paint_monochrome(sprite, target);
                    }
                }
            }
            PrimitiveBatch::PolychromeSprites { range, .. } => {
                for sprite in &scene.polychrome_sprites[range] {
                    if sprite.order >= from {
                        sprite::paint_polychrome(sprite, target);
                    }
                }
            }
            // The renderer paints no scene that has these (`CpuRenderer::can_paint`).
            PrimitiveBatch::SubpixelSprites { .. } | PrimitiveBatch::Surfaces(_) => {}
        }
    }
}
