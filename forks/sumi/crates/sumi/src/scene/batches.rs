//! mirin: the batches of a finished scene, in the order they are drawn.
//! Upstream walks every primitive in every frame to find where each batch
//! ends; the lists are sorted by draw order, so the end is searched for, and
//! only a sprite's texture is looked at one by one.
#![cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]

use std::ops::Range;

use super::{DrawOrder, PrimitiveBatch, PrimitiveKind, Scene};

/// Every kind, in the order they are drawn in where they share an order.
const KINDS: [PrimitiveKind; 8] = [
    PrimitiveKind::Shadow,
    PrimitiveKind::Quad,
    PrimitiveKind::Path,
    PrimitiveKind::Underline,
    PrimitiveKind::MonochromeSprite,
    PrimitiveKind::SubpixelSprite,
    PrimitiveKind::PolychromeSprite,
    PrimitiveKind::Surface,
];

pub(super) struct Batches<'a> {
    scene: &'a Scene,
    /// Where what is left of each of `KINDS` starts, and its draw order.
    left: [(usize, Option<DrawOrder>); 8],
}

/// The batch of `list` that starts at `from`: what is drawn before
/// `(limit, limit_kind)`.
fn ordered<T>(
    list: &[T],
    from: usize,
    is_before: impl Fn(DrawOrder) -> bool,
    order: impl Fn(&T) -> DrawOrder,
) -> Range<usize> {
    let rest = &list[from + 1..];
    // Most batches are short, or all that is left.
    if rest.last().is_none_or(|last| is_before(order(last))) {
        return from..list.len();
    }
    let mut reach = 1;
    while rest
        .get(reach - 1)
        .is_some_and(|item| is_before(order(item)))
    {
        reach *= 2;
    }
    let known = reach / 2;
    let count =
        known + rest[known..reach.min(rest.len())].partition_point(|it| is_before(order(it)));
    from..from + 1 + count
}

/// The start of `range` that is of one texture.
fn of_one_texture<T, K: PartialEq>(
    list: &[T],
    range: Range<usize>,
    texture: impl Fn(&T) -> K,
) -> (K, Range<usize>) {
    let first = texture(&list[range.start]);
    let other = list[range.clone()]
        .iter()
        .position(|item| texture(item) != first);
    let end = other.map_or(range.end, |at| range.start + at);
    (first, range.start..end)
}

impl<'a> Batches<'a> {
    pub(super) fn new(scene: &'a Scene) -> Self {
        let mut batches = Self {
            scene,
            left: [(0, None); 8],
        };
        for at in 0..KINDS.len() {
            batches.start(at, 0);
        }
        batches
    }

    /// What is left of the kind at `at` starts at `from`.
    fn start(&mut self, at: usize, from: usize) {
        let scene = self.scene;
        let order = match KINDS[at] {
            PrimitiveKind::Shadow => scene.shadows.get(from).map(|it| it.order),
            PrimitiveKind::Quad => scene.quads.get(from).map(|it| it.order),
            PrimitiveKind::Path => scene.paths.get(from).map(|it| it.order),
            PrimitiveKind::Underline => scene.underlines.get(from).map(|it| it.order),
            PrimitiveKind::MonochromeSprite => {
                scene.monochrome_sprites.get(from).map(|it| it.order)
            }
            PrimitiveKind::SubpixelSprite => scene.subpixel_sprites.get(from).map(|it| it.order),
            PrimitiveKind::PolychromeSprite => {
                scene.polychrome_sprites.get(from).map(|it| it.order)
            }
            PrimitiveKind::Surface => scene.surfaces.get(from).map(|it| it.order),
        };
        self.left[at] = (from, order);
    }
}

impl Iterator for Batches<'_> {
    type Item = PrimitiveBatch;

    fn next(&mut self) -> Option<PrimitiveBatch> {
        // The first two of what is left, by order and then kind.
        let (mut first, mut second) = (None, None);
        for (at, (_, order)) in self.left.iter().enumerate() {
            let Some(order) = *order else { continue };
            let next = Some((order, at));
            if first.is_none_or(|first| (order, at) < first) {
                second = first;
                first = next;
            } else if second.is_none_or(|second| (order, at) < second) {
                second = next;
            }
        }
        let (_, at) = first?;
        let from = self.left[at].0;
        let is_before = |order| second.is_none_or(|second| (order, at) < second);
        let scene = self.scene;
        macro_rules! ordered {
            ($list:ident) => {
                ordered(&scene.$list, from, is_before, |it| it.order)
            };
        }
        macro_rules! textured {
            ($list:ident) => {
                of_one_texture(&scene.$list, ordered!($list), |it| it.tile.texture_id)
            };
        }
        let (batch, end) = match KINDS[at] {
            PrimitiveKind::Shadow => {
                let range = ordered!(shadows);
                (PrimitiveBatch::Shadows(range.clone()), range.end)
            }
            PrimitiveKind::Quad => {
                let range = ordered!(quads);
                (PrimitiveBatch::Quads(range.clone()), range.end)
            }
            PrimitiveKind::Path => {
                let range = ordered!(paths);
                (PrimitiveBatch::Paths(range.clone()), range.end)
            }
            PrimitiveKind::Underline => {
                let range = ordered!(underlines);
                (PrimitiveBatch::Underlines(range.clone()), range.end)
            }
            PrimitiveKind::MonochromeSprite => {
                let (texture_id, range) = textured!(monochrome_sprites);
                let end = range.end;
                (PrimitiveBatch::MonochromeSprites { texture_id, range }, end)
            }
            PrimitiveKind::SubpixelSprite => {
                let (texture_id, range) = textured!(subpixel_sprites);
                let end = range.end;
                (PrimitiveBatch::SubpixelSprites { texture_id, range }, end)
            }
            PrimitiveKind::PolychromeSprite => {
                let (texture_id, range) = textured!(polychrome_sprites);
                let end = range.end;
                (PrimitiveBatch::PolychromeSprites { texture_id, range }, end)
            }
            PrimitiveKind::Surface => {
                let range = ordered!(surfaces);
                (PrimitiveBatch::Surfaces(range.clone()), range.end)
            }
        };
        self.start(at, end);
        Some(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AtlasTextureId, AtlasTextureKind, AtlasTile, MonochromeSprite, Quad, SpriteAnimationId,
        SubpixelSprite, TransformationMatrix, Underline,
    };

    fn tile(index: u32) -> AtlasTile {
        AtlasTile {
            texture_id: AtlasTextureId {
                index,
                kind: AtlasTextureKind::Monochrome,
            },
            tile_id: crate::TileId(1),
            padding: 0,
            bounds: Default::default(),
        }
    }

    /// Batches are the longest stretches of one kind and texture there are
    /// with everything in the order it is drawn.
    #[test]
    fn batches_found_by_searching_are_those_found_by_walking() {
        let mut state = 11u64;
        let mut below = |most: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % most
        };
        for round in 0..2000 {
            let most = [1, 3, 40, 400][round % 4];
            let mut scene = Scene::default();
            let mut walked = Vec::new();
            for kind in 0..4 {
                let orders = below(3) * below(6) + 1;
                for _ in 0..below(most) {
                    let (order, texture) = (below(orders) as u32, below(12) as u32 / 11);
                    walked.push((order, kind, if kind < 2 { 0 } else { texture }));
                }
            }
            // As `finish` leaves them, but for sprites by their tile's id.
            walked.sort_by_key(|(order, kind, _)| (*order, *kind));
            for (order, kind, texture) in walked.iter().copied() {
                let tile = tile(texture);
                let transformation = TransformationMatrix::unit();
                match kind {
                    0 => scene.quads.push(Quad {
                        order,
                        ..Default::default()
                    }),
                    1 => scene.underlines.push(Underline {
                        order,
                        pad: 0,
                        bounds: Default::default(),
                        content_mask: Default::default(),
                        color: Default::default(),
                        thickness: Default::default(),
                        wavy: false.into(),
                    }),
                    2 => scene.monochrome_sprites.push(MonochromeSprite {
                        order,
                        animation: SpriteAnimationId::default(),
                        bounds: Default::default(),
                        content_mask: Default::default(),
                        color: Default::default(),
                        tile,
                        transformation,
                    }),
                    _ => scene.subpixel_sprites.push(SubpixelSprite {
                        order,
                        pad: 0,
                        bounds: Default::default(),
                        content_mask: Default::default(),
                        color: Default::default(),
                        tile,
                        transformation,
                    }),
                }
            }
            let mut starts = [0; 4];
            let expected: Vec<_> = walked
                .chunk_by(|one, next| (one.1, one.2) == (next.1, next.2))
                .map(|batch| {
                    let (_, kind, texture) = batch[0];
                    let from = starts[kind];
                    starts[kind] += batch.len();
                    (kind, texture, from..starts[kind])
                })
                .collect();
            let found: Vec<_> = Batches::new(&scene)
                .map(|batch| match batch {
                    PrimitiveBatch::Quads(range) => (0, 0, range),
                    PrimitiveBatch::Underlines(range) => (1, 0, range),
                    PrimitiveBatch::MonochromeSprites { texture_id, range } => {
                        (2, texture_id.index, range)
                    }
                    PrimitiveBatch::SubpixelSprites { texture_id, range } => {
                        (3, texture_id.index, range)
                    }
                    other => panic!("{other:?} in a scene without any"),
                })
                .collect();
            assert_eq!(found, expected, "round {round}");
        }
    }
}
