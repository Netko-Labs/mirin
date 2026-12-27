//! mirin: write a subtree's new drawing over its old one in a finished scene
//! (`Window::patch_frame`, `docs/metal/patch-frame.md`).
//!
//! A primitive of the same kind and atlas texture, in the same place under
//! the same mask, overlaps what the old one did, so it has the draw order
//! the old one had. It goes over it in its operation and in its sorted list.
// conventions: >300 lines — what fits and where it is written are one argument; split when next touched

use super::*;

/// What `Scene::fit` found: where each new primitive goes in its list.
#[derive(Default)]
pub(crate) struct Fitted {
    operations: Vec<(usize, PaintOperation)>,
    shadows: Vec<(usize, Shadow)>,
    quads: Vec<(usize, Quad)>,
    underlines: Vec<(usize, Underline)>,
    monochrome_sprites: Vec<(usize, MonochromeSprite)>,
    subpixel_sprites: Vec<(usize, SubpixelSprite)>,
    polychrome_sprites: Vec<(usize, PolychromeSprite)>,
}

/// The primitives of one kind that show in a drawing, old and new.
#[derive(Default)]
struct Pairs {
    shadows: Vec<(Shadow, Shadow)>,
    quads: Vec<(Quad, Quad)>,
    underlines: Vec<(Underline, Underline)>,
    monochrome_sprites: Vec<(MonochromeSprite, MonochromeSprite)>,
    subpixel_sprites: Vec<(SubpixelSprite, SubpixelSprite)>,
    polychrome_sprites: Vec<(PolychromeSprite, PolychromeSprite)>,
}

/// A primitive kept in a list sorted by `key` (`Scene::finish`).
pub(super) trait Listed: Copy {
    fn key(&self) -> (DrawOrder, u32);
    fn place(&self) -> (Bounds<ScaledPixels>, ContentMask<ScaledPixels>);
    /// Whether both draw the same, whatever their draw orders.
    fn draws_same(&self, other: &Self) -> bool;
    fn with_order(self, order: DrawOrder) -> Self;

    /// Whether `new` may take this one's place in the list.
    fn admits(&self, new: &Self) -> bool {
        self.place() == new.place() && self.key().1 == new.key().1
    }
}

macro_rules! listed {
    ($kind:ty, $minor:expr, [$($field:ident),*]) => {
        impl Listed for $kind {
            fn key(&self) -> (DrawOrder, u32) {
                let minor: fn(&$kind) -> u32 = $minor;
                (self.order, minor(self))
            }

            fn place(&self) -> (Bounds<ScaledPixels>, ContentMask<ScaledPixels>) {
                (self.bounds, self.content_mask)
            }

            fn draws_same(&self, other: &Self) -> bool {
                self.place() == other.place() $(&& self.$field == other.$field)*
            }

            fn with_order(self, order: DrawOrder) -> Self {
                Self { order, ..self }
            }
        }
    };
}

listed!(
    Shadow,
    |_| 0,
    [
        blur_radius,
        corner_radii,
        color,
        shape_bounds,
        shape_corner_radii,
        caster_bounds,
        inset
    ]
);
listed!(
    Quad,
    |_| 0,
    [
        border_style,
        background,
        border_color,
        corner_radii,
        border_widths
    ]
);
listed!(Underline, |_| 0, [color, thickness, wavy]);
listed!(
    MonochromeSprite,
    |sprite| sprite.tile.texture_id.index,
    [animation, tile, color, transformation]
);
listed!(
    SubpixelSprite,
    |sprite| sprite.tile.texture_id.index,
    [tile, color, transformation]
);
listed!(
    PolychromeSprite,
    |sprite| sprite.tile.texture_id.index,
    [tile, grayscale, opacity, corner_radii]
);

/// Pair `old` with `new`: whether `new` may go where `old` is, and whether
/// anything is to be written. `None`: it may not.
fn pair<T: Listed>(old: &T, new: &T, pairs: &mut Vec<(T, T)>) -> Option<bool> {
    if !old.admits(new) {
        return None;
    }
    let (bounds, mask) = old.place();
    if !bounds.intersect(&mask.bounds).is_empty() {
        pairs.push((*old, *new));
    }
    Some(!old.draws_same(new))
}

/// Find where in the sorted `list` the drawing's primitives are and note
/// what changes. A drawing's primitives of one key went into the list one
/// after another and the sort is stable, so they are a block of it; two
/// blocks in the same places can't be told apart.
fn locate<T: Listed>(pairs: &mut [(T, T)], list: &[T], writes: &mut Vec<(usize, T)>) -> bool {
    pairs.sort_by_key(|(old, _)| old.key());
    for block in pairs.chunk_by(|(one, _), (next, _)| one.key() == next.key()) {
        if block.iter().all(|(old, new)| old.draws_same(new)) {
            continue;
        }
        let key = block[0].0.key();
        let from = list.partition_point(|listed| listed.key() < key);
        let same = list[from..].partition_point(|listed| listed.key() == key);
        let first = block[0].0.place();
        let mut found = list[from..from + same]
            .windows(block.len())
            .enumerate()
            .filter(|(_, listed)| {
                listed[0].place() == first
                    && listed
                        .iter()
                        .zip(block)
                        .all(|(listed, (old, _))| listed.place() == old.place())
            })
            .map(|(at, _)| from + at);
        let (Some(at), None) = (found.next(), found.next()) else {
            return false;
        };
        for (offset, (old, new)) in block.iter().enumerate() {
            if !old.draws_same(new) {
                writes.push((at + offset, new.with_order(key.0)));
            }
        }
    }
    true
}

impl Scene {
    /// Whether `new`, drawn apart, may be written over the operations at
    /// `range`: the same operations, each drawing in the same place.
    /// `same_mask` says whether a mask of the old one and one of the new are
    /// the same.
    pub(crate) fn fit(
        &self,
        range: Range<usize>,
        drawn: &Scene,
        new: Range<usize>,
        same_mask: impl Fn(MaskId, MaskId) -> bool,
    ) -> Option<Fitted> {
        let caret = self.caret.as_ref();
        if range.len() != new.len()
            || caret.is_some_and(|fade| range.contains(&fade.operation))
            || drawn.caret.is_some()
            || !drawn.animations.is_empty()
        {
            return None;
        }
        let old_operations = self.paint_operations.get(range.clone())?;
        let new_operations = drawn.paint_operations.get(new)?;
        let mut fitted = Fitted::default();
        let mut pairs = Pairs::default();
        let mut depth = 0;
        for (index, (old, new)) in range.zip(old_operations.iter().zip(new_operations)) {
            let changed = match (old, new) {
                (PaintOperation::StartLayer, PaintOperation::StartLayer) => {
                    depth += 1;
                    false
                }
                (PaintOperation::EndLayer, PaintOperation::EndLayer) => {
                    depth -= 1;
                    false
                }
                (
                    PaintOperation::Primitive(old, old_mask),
                    PaintOperation::Primitive(new, new_mask),
                ) if same_mask(*old_mask, *new_mask) => self.pair(old, new, &mut pairs)?,
                (
                    PaintOperation::Strip(old, old_strip, old_mask),
                    PaintOperation::Strip(new, new_strip, new_mask),
                ) if same_mask(*old_mask, *new_mask)
                    && old_strip.bounds == new_strip.bounds
                    && old_strip.mask == new_strip.mask =>
                {
                    self.pair(old, new, &mut pairs)?
                }
                (PaintOperation::Glyphs(old, old_mask), PaintOperation::Glyphs(new, new_mask))
                    if same_mask(*old_mask, *new_mask) =>
                {
                    old.pair(new, |old, new| {
                        pair(old, new, &mut pairs.monochrome_sprites)
                    })?
                }
                _ => return None,
            };
            if changed {
                // What a layer inside a layer draws goes into the lists apart.
                if depth > 1 {
                    return None;
                }
                fitted.operations.push((index, new.over(old)));
            }
        }
        let fits = locate(&mut pairs.shadows, &self.shadows, &mut fitted.shadows)
            && locate(&mut pairs.quads, &self.quads, &mut fitted.quads)
            && locate(
                &mut pairs.underlines,
                &self.underlines,
                &mut fitted.underlines,
            )
            && locate(
                &mut pairs.monochrome_sprites,
                &self.monochrome_sprites,
                &mut fitted.monochrome_sprites,
            )
            && locate(
                &mut pairs.subpixel_sprites,
                &self.subpixel_sprites,
                &mut fitted.subpixel_sprites,
            )
            && locate(
                &mut pairs.polychrome_sprites,
                &self.polychrome_sprites,
                &mut fitted.polychrome_sprites,
            );
        fits.then_some(fitted)
    }

    fn pair(&self, old: &Primitive, new: &Primitive, pairs: &mut Pairs) -> Option<bool> {
        match (old, new) {
            (Primitive::Shadow(old), Primitive::Shadow(new)) => pair(old, new, &mut pairs.shadows),
            (Primitive::Quad(old), Primitive::Quad(new)) => pair(old, new, &mut pairs.quads),
            (Primitive::Underline(old), Primitive::Underline(new)) => {
                pair(old, new, &mut pairs.underlines)
            }
            (Primitive::MonochromeSprite(old), Primitive::MonochromeSprite(new))
                if self.animation(old).is_none() =>
            {
                pair(old, new, &mut pairs.monochrome_sprites)
            }
            (Primitive::SubpixelSprite(old), Primitive::SubpixelSprite(new)) => {
                pair(old, new, &mut pairs.subpixel_sprites)
            }
            (Primitive::PolychromeSprite(old), Primitive::PolychromeSprite(new)) => {
                pair(old, new, &mut pairs.polychrome_sprites)
            }
            // A path's tiles and a surface's lease belong to their frame.
            _ => None,
        }
    }

    /// Write what `fit` found.
    pub(crate) fn put(&mut self, fitted: Fitted) {
        fn put<T>(list: &mut [T], writes: Vec<(usize, T)>) {
            for (index, new) in writes {
                list[index] = new;
            }
        }
        put(&mut self.paint_operations, fitted.operations);
        put(&mut self.shadows, fitted.shadows);
        put(&mut self.quads, fitted.quads);
        put(&mut self.underlines, fitted.underlines);
        put(&mut self.monochrome_sprites, fitted.monochrome_sprites);
        put(&mut self.subpixel_sprites, fitted.subpixel_sprites);
        put(&mut self.polychrome_sprites, fitted.polychrome_sprites);
    }
}

impl PaintOperation {
    fn mask_id(&self) -> Option<MaskId> {
        match self {
            Self::Primitive(_, id) | Self::Strip(_, _, id) | Self::Glyphs(_, id) => Some(*id),
            Self::StartLayer | Self::EndLayer => None,
        }
    }

    /// This operation with the draw order and the mask of `old`.
    fn over(&self, old: &Self) -> Self {
        let mut new = self.clone();
        if let (Some(new), Some(old)) = (new.primitive_mut(), old.primitive()) {
            new.set_order(old.order());
        }
        if let (Self::Glyphs(new, _), Self::Glyphs(old, _)) = (&mut new, old) {
            new.order = old.order;
        }
        if let (Some(new), Some(old)) = (new.mask_id_mut(), old.mask_id()) {
            *new = old;
        }
        new
    }
}
