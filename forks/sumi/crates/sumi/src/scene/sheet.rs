//! mirin: what was drawn anew in one frame, kept whole and unchanged for as
//! long as a later frame shows a part of it (`pieces.rs`). Lists by kind, in
//! the sequence their primitives are painted in; each primitive says which
//! operation of the sheet it is. A stretch of operations that cuts no layer
//! is a stretch of every list.

use super::{
    AtlasTile, Bounds, ContentMask, DrawOrder, Hsla, MaskId, MonochromeSprite, PaintSurface,
    PaintedPath, Point, PolychromeSprite, Primitive, Quad, ScaledPixels, Shadow, SpriteAnimation,
    SpriteAnimationId, SubpixelSprite, TransformationMatrix, Underline,
};
use std::ops::Range;

pub(super) const NONE: u32 = u32::MAX;

/// How a primitive was put in its sheet.
#[derive(Clone, Copy)]
pub(super) struct Under {
    pub(super) op: u32,
    /// The mask it was drawn under, numbered as in the frame that drew it.
    pub(super) mask: MaskId,
    /// Its strip in `Sheet::strips` (`Scene::insert_strip`), or `NONE`.
    pub(super) strip: u32,
    /// How far it may show wherever the retained subtree it was drawn in is
    /// copied: what the masks pushed inside that subtree let through.
    pub(super) reach: Bounds<ScaledPixels>,
}

#[derive(Clone)]
pub(super) struct Item<T> {
    pub(super) primitive: T,
    pub(super) under: Under,
}

/// A primitive a sheet keeps, as a copy changes it.
pub(super) trait Placed: Clone {
    fn order_mut(&mut self) -> &mut DrawOrder;
    fn bounds(&self) -> Bounds<ScaledPixels>;
    fn shown(&self) -> Bounds<ScaledPixels>;
    /// Never of a path (its tiles stay where they were binned), a surface or
    /// an animated sprite: what holds one is not moved (`SceneReach`).
    fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>);
}

macro_rules! placed {
    ($($kind:ty),*) => {$(
        impl Placed for $kind {
            fn order_mut(&mut self) -> &mut DrawOrder {
                &mut self.order
            }
            fn bounds(&self) -> Bounds<ScaledPixels> {
                self.bounds
            }
    fn shown(&self) -> Bounds<ScaledPixels> {
                self.bounds.intersect(&self.content_mask.bounds)
            }
            fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
                self.bounds.origin += by;
                self.content_mask = mask;
            }
        }
    )*};
}
placed!(Quad, Underline, PolychromeSprite, PaintSurface);

impl Placed for Shadow {
    fn order_mut(&mut self) -> &mut DrawOrder {
        &mut self.order
    }
    fn bounds(&self) -> Bounds<ScaledPixels> {
        self.bounds
    }
    fn shown(&self) -> Bounds<ScaledPixels> {
        self.bounds.intersect(&self.content_mask.bounds)
    }
    fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
        self.bounds.origin += by;
        self.shape_bounds.origin += by;
        self.caster_bounds.origin += by;
        self.content_mask = mask;
    }
}

impl Placed for PaintedPath {
    fn order_mut(&mut self) -> &mut DrawOrder {
        &mut self.order
    }
    fn bounds(&self) -> Bounds<ScaledPixels> {
        self.bounds
    }
    fn shown(&self) -> Bounds<ScaledPixels> {
        self.clipped_bounds()
    }
    fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
        self.bounds.origin += by;
        self.paint.content_mask = mask;
    }
}

macro_rules! placed_sprite {
    ($($kind:ty),*) => {$(
        impl Placed for $kind {
            fn order_mut(&mut self) -> &mut DrawOrder {
                &mut self.order
            }
            fn bounds(&self) -> Bounds<ScaledPixels> {
                self.bounds
            }
    fn shown(&self) -> Bounds<ScaledPixels> {
                self.transformation
                    .transform_bounds(self.bounds)
                    .intersect(&self.content_mask.bounds)
            }
            fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
                self.bounds.origin += by;
                self.content_mask = mask;
            }
        }
    )*};
}
placed_sprite!(MonochromeSprite, SubpixelSprite);

/// The part of a glyph's sprite that is its own: the clip and draw order are
/// its run's, the transformation none.
#[derive(Clone, Copy)]
pub(crate) struct GridGlyph {
    pub(crate) bounds: Bounds<ScaledPixels>,
    pub(crate) tile: AtlasTile,
    pub(crate) color: Hsla,
    pub(crate) variant: u8,
}

impl GridGlyph {
    /// Its sprite, for a copy to say where it is, its clip and draw order.
    pub(super) fn sprite(self) -> MonochromeSprite {
        MonochromeSprite {
            order: 0,
            // The subpixel variant where upstream has no pad left.
            animation: SpriteAnimationId::glyph_variant(self.variant),
            tile: self.tile,
            bounds: self.bounds,
            content_mask: ContentMask::default(),
            color: self.color,
            transformation: TransformationMatrix::unit(),
        }
    }
}

/// Glyphs drawn one after another under one mask in one layer (a line of
/// text, a row of a cell grid), or one monochrome sprite that is no glyph.
/// They share a list, being painted in sequence.
#[derive(Clone)]
pub(super) struct Run {
    pub(super) under: Under,
    pub(super) order: DrawOrder,
    pub(super) clip: ContentMask<ScaledPixels>,
    /// How far its glyphs reach, shown or not.
    pub(super) full: Bounds<ScaledPixels>,
    pub(super) glyphs: Range<u32>,
    /// In `Sheet::sprites`; `NONE` for glyphs.
    pub(super) sprite: u32,
}

#[derive(Clone, Default)]
pub(super) struct Sheet {
    pub(super) ops: u32,
    pub(super) shadows: Vec<Item<Shadow>>,
    pub(super) quads: Vec<Item<Quad>>,
    pub(super) paths: Vec<Item<PaintedPath>>,
    pub(super) underlines: Vec<Item<Underline>>,
    pub(super) runs: Vec<Run>,
    pub(super) subpixel_sprites: Vec<Item<SubpixelSprite>>,
    pub(super) polychrome_sprites: Vec<Item<PolychromeSprite>>,
    pub(super) surfaces: Vec<Item<PaintSurface>>,
    pub(super) glyphs: Vec<MonochromeSprite>,
    pub(super) sprites: Vec<MonochromeSprite>,
    pub(super) strips: Vec<Bounds<ScaledPixels>>,
    /// Of the sprites that have one, by operation.
    pub(super) animations: Vec<(u32, SpriteAnimation)>,
}

/// Where a stretch of operations is in each of a sheet's lists.
pub(super) type Lists = [Range<u32>; 8];

/// Where the operations `ops` are in `within` of a list, whose entries say
/// theirs in ascending order.
fn locate<T>(
    list: &[T],
    within: &Range<u32>,
    ops: &Range<u32>,
    op: impl Fn(&T) -> u32,
) -> Range<u32> {
    if within.is_empty() {
        return within.clone();
    }
    let list = &list[within.start as usize..within.end as usize];
    let from = list.partition_point(|entry| op(entry) < ops.start);
    let len = list[from..].partition_point(|entry| op(entry) < ops.end);
    let start = within.start + from as u32;
    start..start + len as u32
}

fn op<T>(item: &Item<T>) -> u32 {
    item.under.op
}

impl Sheet {
    pub(super) fn ends(&self) -> [u32; 8] {
        [
            self.shadows.len(),
            self.quads.len(),
            self.paths.len(),
            self.underlines.len(),
            self.runs.len(),
            self.subpixel_sprites.len(),
            self.polychrome_sprites.len(),
            self.surfaces.len(),
        ]
        .map(|len| len as u32)
    }

    /// Where the operations `ops` are in each list, in the stretch `within`.
    pub(super) fn find(&self, ops: &Range<u32>, within: &Lists) -> Lists {
        [
            locate(&self.shadows, &within[0], ops, op),
            locate(&self.quads, &within[1], ops, op),
            locate(&self.paths, &within[2], ops, op),
            locate(&self.underlines, &within[3], ops, op),
            locate(&self.runs, &within[4], ops, |run| run.under.op),
            locate(&self.subpixel_sprites, &within[5], ops, op),
            locate(&self.polychrome_sprites, &within[6], ops, op),
            locate(&self.surfaces, &within[7], ops, op),
        ]
    }

    /// The animation of the sprite that is the operation `op`, if any.
    pub(super) fn animation(&self, sprite: &MonochromeSprite, op: u32) -> Option<&SpriteAnimation> {
        if !sprite.animation.is_animation() {
            return None;
        }
        let mut animations = self.animations.iter();
        animations.find(|(at, _)| *at == op).map(|(_, of)| of)
    }

    /// The capacity its lists have goes to the next sheet.
    pub(super) fn clear(&mut self) {
        self.ops = 0;
        self.shadows.clear();
        self.quads.clear();
        self.paths.clear();
        self.underlines.clear();
        self.runs.clear();
        self.subpixel_sprites.clear();
        self.polychrome_sprites.clear();
        self.surfaces.clear();
        self.glyphs.clear();
        self.sprites.clear();
        self.strips.clear();
        self.animations.clear();
    }

    /// Adds a primitive whose draw order is known.
    pub(super) fn push(&mut self, primitive: Primitive, under: Under) {
        match primitive {
            Primitive::Shadow(primitive) => self.shadows.push(Item { primitive, under }),
            Primitive::Quad(primitive) => self.quads.push(Item { primitive, under }),
            Primitive::Path(primitive) => self.paths.push(Item { primitive, under }),
            Primitive::Underline(primitive) => self.underlines.push(Item { primitive, under }),
            Primitive::MonochromeSprite(sprite) => {
                self.runs.push(Run {
                    under,
                    order: sprite.order,
                    clip: sprite.content_mask,
                    full: sprite.bounds,
                    glyphs: 0..0,
                    sprite: self.sprites.len() as u32,
                });
                self.sprites.push(sprite);
            }
            Primitive::SubpixelSprite(primitive) => {
                self.subpixel_sprites.push(Item { primitive, under })
            }
            Primitive::PolychromeSprite(primitive) => {
                self.polychrome_sprites.push(Item { primitive, under })
            }
            Primitive::Surface(primitive) => self.surfaces.push(Item { primitive, under }),
        }
    }

    /// Adds the operations `ops` of `from`, `lists` of it, as they are there
    /// but for their numbers. Where they are here.
    pub(super) fn extend(&mut self, from: &Sheet, ops: &Range<u32>, lists: &Lists) -> Lists {
        let first_op = self.ops;
        let starts = self.ends();
        let strips = &mut self.strips;
        let mut under = |mut under: Under| {
            under.op = under.op - ops.start + first_op;
            if under.strip != NONE {
                strips.push(from.strips[under.strip as usize]);
                under.strip = strips.len() as u32 - 1;
            }
            under
        };
        macro_rules! copy {
            ($($at:expr => $list:ident),*) => {$(
                let range = lists[$at].start as usize..lists[$at].end as usize;
                self.$list.extend(from.$list[range].iter().map(|item| Item {
                    primitive: item.primitive.clone(),
                    under: under(item.under),
                }));
            )*};
        }
        copy!(
            0 => shadows, 1 => quads, 2 => paths, 3 => underlines,
            5 => subpixel_sprites, 6 => polychrome_sprites, 7 => surfaces
        );
        for run in &from.runs[lists[4].start as usize..lists[4].end as usize] {
            let mut copy = run.clone();
            copy.under = under(run.under);
            if run.sprite != NONE {
                copy.sprite = self.sprites.len() as u32;
                self.sprites.push(from.sprites[run.sprite as usize]);
            }
            let start = self.glyphs.len() as u32;
            self.glyphs.extend_from_slice(
                &from.glyphs[run.glyphs.start as usize..run.glyphs.end as usize],
            );
            copy.glyphs = start..self.glyphs.len() as u32;
            self.runs.push(copy);
        }
        self.animations.extend(
            from.animations
                .iter()
                .filter(|(op, _)| ops.contains(op))
                .map(|(op, animation)| (op - ops.start + first_op, *animation)),
        );
        self.ops += ops.end - ops.start;
        let ends = self.ends();
        std::array::from_fn(|at| starts[at]..ends[at])
    }
}
