//! mirin: a subtree's new drawing in the place of its old one in a finished
//! scene (`Window::patch_frame`, `docs/metal/patch-frame.md`).
//!
//! A primitive of the same kind and atlas texture, in the same place under
//! the same mask and reaching as far, overlaps what the old one did, so it
//! has the draw order the old one had. It is written over it in its sorted
//! list. The sheet the old one is in is left as it is, for whatever else
//! shares it: the new ones go into a sheet of their own, and the pieces that
//! held the old ones become pieces of that. What was only copied into the
//! new drawing (a retained subtree inside it) keeps the pieces it has.
// conventions: >300 lines — what fits and where it is written are one argument; split when next touched

use super::{
    pieces::{FRESH, Writing},
    sheet::{Item, Lists, NONE, Placed, Under},
    *,
};

/// What `Scene::fit` found: the pieces that take the place of the ones at
/// `at` (none where nothing changed; those of sheet `FRESH` are of the new
/// drawing's), and where each new primitive goes in its list.
#[derive(Default)]
pub(crate) struct Fitted {
    at: Range<usize>,
    pieces: Vec<Piece>,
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
pub(super) trait Listed: Placed + Copy {
    fn key(&self) -> (DrawOrder, u32);
    fn area(&self) -> (Bounds<ScaledPixels>, ContentMask<ScaledPixels>);
    /// Whether both draw the same, whatever their draw orders.
    fn draws_same(&self, other: &Self) -> bool;
    fn with_order(self, order: DrawOrder) -> Self;

    /// Whether `new` may take this one's place in the list.
    fn admits(&self, new: &Self) -> bool {
        self.area() == new.area() && self.key().1 == new.key().1
    }
}

macro_rules! listed {
    ($kind:ty, $minor:expr, [$($field:ident),*]) => {
        impl Listed for $kind {
            fn key(&self) -> (DrawOrder, u32) {
                let minor: fn(&$kind) -> u32 = $minor;
                (self.order, minor(self))
            }

            fn area(&self) -> (Bounds<ScaledPixels>, ContentMask<ScaledPixels>) {
                (self.bounds, self.content_mask)
            }

            fn draws_same(&self, other: &Self) -> bool {
                self.area() == other.area() $(&& self.$field == other.$field)*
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
    if !old.shown().is_empty() {
        pairs.push((*old, *new));
    }
    Some(!old.draws_same(new))
}

/// Where in the sorted `list` the primitives of one key a stretch painted
/// (`old`, `len` of them) are. They went into the list one after another and
/// the sort is stable, so they are a block of it; two blocks in the same
/// places can't be told apart.
pub(super) fn find_block<'a, T: Listed + 'a>(
    list: &[T],
    len: usize,
    old: impl Fn(usize) -> &'a T,
) -> Option<usize> {
    let key = old(0).key();
    let from = list.partition_point(|listed| listed.key() < key);
    let same = list[from..].partition_point(|listed| listed.key() == key);
    let first = old(0).area();
    let mut found = list[from..from + same]
        .windows(len)
        .enumerate()
        .filter(|(_, listed)| {
            listed[0].area() == first
                && listed
                    .iter()
                    .enumerate()
                    .all(|(at, listed)| listed.area() == old(at).area())
        })
        .map(|(at, _)| from + at);
    found.next().filter(|_| found.next().is_none())
}

/// Find where in the sorted `list` the primitives of a stretch are and note
/// what changes.
fn locate<T: Listed>(pairs: &mut [(T, T)], list: &[T], writes: &mut Vec<(usize, T)>) -> bool {
    pairs.sort_by_key(|(old, _)| old.key());
    for block in pairs.chunk_by(|(one, _), (next, _)| one.key() == next.key()) {
        if block.iter().all(|(old, new)| old.draws_same(new)) {
            continue;
        }
        let key = block[0].0.key();
        let Some(at) = find_block(list, block.len(), |at| &block[at].0) else {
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

/// A part of a piece of the finished scene, and the stretch of the new
/// drawing's sheet that may take its place.
struct Fit<'a, F> {
    sheet: &'a Sheet,
    old: &'a Piece,
    writing: Writing<'a>,
    /// The first operation of the stretch.
    first: u32,
    same_mask: &'a F,
}

fn span(range: &Range<u32>) -> Range<usize> {
    range.start as usize..range.end as usize
}

impl<F: Fn(MaskId, MaskId) -> bool> Fit<'_, F> {
    /// Whether `new` was put down as `old` was; it is then numbered as that.
    fn under(&self, old: &Under, new: &mut Under, strips: &[Bounds<ScaledPixels>]) -> Option<()> {
        let by = self.old.by.unwrap_or_default();
        let same_strip = match (old.strip, new.strip) {
            (NONE, NONE) => true,
            (NONE, _) | (_, NONE) => false,
            (old, new) => self.sheet.strips[old as usize] + by == strips[new as usize],
        };
        let fits = same_strip
            && old.op - self.old.ops.start == new.op - self.first
            && old.reach + by == new.reach
            && (self.same_mask)(self.old.masks.id(old.mask), new.mask);
        new.mask = old.mask;
        fits.then_some(())
    }

    fn items<T: Listed>(
        &self,
        old: &[Item<T>],
        new: &mut [Item<T>],
        strips: &[Bounds<ScaledPixels>],
        pairs: &mut Vec<(T, T)>,
    ) -> Option<bool> {
        let mut changed = false;
        for (old, new) in old.iter().zip(new) {
            self.under(&old.under, &mut new.under, strips)?;
            changed |= pair(&self.writing.written(old), &new.primitive, pairs)?;
            *new.primitive.order_mut() = old.primitive.key().0;
        }
        Some(changed)
    }

    fn runs(
        &self,
        new: &mut Sheet,
        lists: &Lists,
        pairs: &mut Vec<(MonochromeSprite, MonochromeSprite)>,
    ) -> Option<bool> {
        let old = &self.sheet.runs[span(&self.old.lists[4])];
        let by = self.old.by.unwrap_or_default();
        let mut changed = false;
        for (old, run) in old.iter().zip(&mut new.runs[span(&lists[4])]) {
            self.under(&old.under, &mut run.under, &new.strips)?;
            let clip = match self.old.by {
                Some(by) => self.writing.clip(&old.under, by),
                None => old.clip,
            };
            let order = old.order.wrapping_add(self.old.raise);
            match (old.sprite, run.sprite) {
                (NONE, NONE) if old.glyphs.len() == run.glyphs.len() => {
                    let glyphs = self.sheet.glyphs[span(&old.glyphs)].iter();
                    for (old, new) in glyphs.zip(&new.glyphs[span(&run.glyphs)]) {
                        let (mut old, mut new) = (*old, *new);
                        old.order = order;
                        old.place(by, clip);
                        new.content_mask = run.clip;
                        changed |= pair(&old, &new, pairs)?;
                    }
                }
                (NONE, _) | (_, NONE) => return None,
                (old, new_sprite) => {
                    let mut old = self.sheet.sprites[old as usize];
                    let sprite = &new.sprites[new_sprite as usize];
                    if old.animation.is_animation() || sprite.animation.is_animation() {
                        return None;
                    }
                    old.order = order;
                    old.place(by, clip);
                    changed |= pair(&old, sprite, pairs)?;
                }
            }
            run.order = old.order;
        }
        Some(changed)
    }

    /// Whether the operations `lists` of `new` may take the part's place,
    /// and whether any differs. They then have the draw orders and masks of
    /// the ones there, as those are in their sheet.
    fn take(&self, new: &mut Sheet, lists: &Lists, pairs: &mut Pairs) -> Option<bool> {
        let mut counts = self.old.lists.iter().zip(lists);
        // A path's tiles and a surface's lease belong to their frame.
        if !counts.all(|(old, new)| old.len() == new.len())
            || !lists[2].is_empty()
            || !lists[7].is_empty()
        {
            return None;
        }
        let mut changed = self.runs(new, lists, &mut pairs.monochrome_sprites)?;
        macro_rules! items {
            ($($at:expr => $list:ident),*) => {$(
                changed |= self.items(
                    &self.sheet.$list[span(&self.old.lists[$at])],
                    &mut new.$list[span(&lists[$at])],
                    &new.strips,
                    &mut pairs.$list,
                )?;
            )*};
        }
        items!(
            0 => shadows, 1 => quads, 3 => underlines,
            5 => subpixel_sprites, 6 => polychrome_sprites
        );
        Some(changed)
    }
}

impl Scene {
    /// Whether what `drawn` has at `new`, drawn apart, may take the place of
    /// the operations at `range`: the same operations, each drawing in the
    /// same place. `same_mask` says whether a mask of this scene and one of
    /// `drawn` are the same.
    pub(crate) fn fit(
        &self,
        range: Range<usize>,
        drawn: &mut Scene,
        new: Range<usize>,
        same_mask: impl Fn(MaskId, MaskId) -> bool,
    ) -> Option<Fitted> {
        if range.len() != new.len() || drawn.caret.is_some() || !drawn.animations.is_empty() {
            return None;
        }
        drawn.close_fresh();
        let mut fitted = Fitted {
            at: range.clone(),
            ..Fitted::default()
        };
        let mut pairs = Pairs::default();
        let mut changed = false;
        let drawn_parts: Vec<Piece> = drawn.parts(new, range.start).collect();
        for part in drawn_parts {
            for old in self.parts(part.start..part.end(), part.start) {
                let sheet = &self.sheets[old.sheet as usize];
                if part.sheet != FRESH {
                    let is_copy = Rc::ptr_eq(sheet, &drawn.sheets[part.sheet as usize])
                        && old.ops == part.ops
                        && old.by.unwrap_or_default() == part.by.unwrap_or_default();
                    if !is_copy {
                        return None;
                    }
                    // What it shows is in the lists between the rest.
                    self.locate(&mut pairs, &mut fitted)?;
                    fitted.pieces.push(old);
                    continue;
                }
                let holds_caret = self.caret.as_ref().is_some_and(|fade| {
                    fade.sheet == old.sheet as usize && old.ops.contains(&fade.operation)
                });
                if holds_caret {
                    return None;
                }
                let first = part.ops.start + (old.start - part.start) as u32;
                let ops = first..first + (old.ops.end - old.ops.start);
                let lists = drawn.fresh.find(&ops, &part.lists);
                let fit = Fit {
                    sheet,
                    old: &old,
                    writing: old.writing(sheet, &self.covers),
                    first,
                    same_mask: &same_mask,
                };
                changed |= fit.take(&mut drawn.fresh, &lists, &mut pairs)?;
                fitted.pieces.push(old.redrawn(ops, lists));
            }
        }
        if !changed {
            fitted.pieces.clear();
            return Some(fitted);
        }
        self.locate(&mut pairs, &mut fitted)?;
        Some(fitted)
    }

    /// Note where the primitives of a stretch drawn anew go, and forget them.
    fn locate(&self, pairs: &mut Pairs, fitted: &mut Fitted) -> Option<()> {
        macro_rules! locate {
            ($($list:ident),*) => {$(
                if !locate(&mut pairs.$list, &self.$list, &mut fitted.$list) {
                    return None;
                }
                pairs.$list.clear();
            )*};
        }
        locate!(
            shadows,
            quads,
            underlines,
            monochrome_sprites,
            subpixel_sprites,
            polychrome_sprites
        );
        Some(())
    }

    /// Put in what `fit` found of `drawn`.
    pub(crate) fn put(&mut self, fitted: impl IntoIterator<Item = Fitted>, drawn: &Scene) {
        fn put<T>(list: &mut [T], writes: Vec<(usize, T)>) {
            for (index, new) in writes {
                list[index] = new;
            }
        }
        let place = self.sheets.len() as u32;
        let mut own = Sheet::default();
        for mut fitted in fitted {
            for piece in &mut fitted.pieces {
                if piece.sheet == FRESH {
                    piece.move_to(&drawn.fresh, &mut own);
                    piece.sheet = place;
                }
            }
            if !fitted.pieces.is_empty() {
                self.replace_pieces(fitted.at, fitted.pieces);
            }
            put(&mut self.shadows, fitted.shadows);
            put(&mut self.quads, fitted.quads);
            put(&mut self.underlines, fitted.underlines);
            put(&mut self.monochrome_sprites, fitted.monochrome_sprites);
            put(&mut self.subpixel_sprites, fitted.subpixel_sprites);
            put(&mut self.polychrome_sprites, fitted.polychrome_sprites);
        }
        if own.ops > 0 {
            self.sheets.push(Rc::new(own));
        }
    }
}
