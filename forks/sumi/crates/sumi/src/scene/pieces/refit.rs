//! mirin: a subtree's new drawing in the place of its old one in a finished
//! scene, where it draws other primitives than that did, or elsewhere
//! (`Retained::live`; `patch.rs` is for one that draws the same). The old
//! ones are taken out of the sorted lists. The new ones keep their draw
//! orders among themselves, raised as one to where what is painted before
//! the subtree is under them and what is painted after it over them; where
//! no such place is found a whole frame is drawn.
// conventions: >300 lines — what is found and where it is put are one argument; split when next touched

use super::super::{
    MonochromeSprite, PolychromeSprite, PrimitiveKind, Quad, Shadow, SpriteAnimation,
    SubpixelSprite, Underline,
    caret::CaretFade,
    patch::{Listed, find_block},
    sheet::Placed,
};
use super::{write::Output, *};

/// What takes the place of what in a sorted list: `edits` in the order they
/// are in it, each the range that goes and which of `new` come.
struct Moves<T> {
    edits: Vec<(Range<usize>, Range<usize>)>,
    new: Vec<T>,
}

/// What `Scene::refit` found.
pub(crate) struct Refit {
    at: Range<usize>,
    pieces: Vec<Piece>,
    shadows: Moves<Shadow>,
    quads: Moves<Quad>,
    underlines: Moves<Underline>,
    monochrome_sprites: Moves<MonochromeSprite>,
    subpixel_sprites: Moves<SubpixelSprite>,
    polychrome_sprites: Moves<PolychromeSprite>,
    /// Which of the new quads is a caret that fades.
    caret: Option<usize>,
    /// Whether the caret that fades in the scene goes with the old drawing.
    ends_fade: bool,
}

/// What a drawing shows.
#[derive(Default)]
struct Shown {
    shadows: Vec<Shadow>,
    quads: Vec<Quad>,
    underlines: Vec<Underline>,
    monochrome_sprites: Vec<MonochromeSprite>,
    subpixel_sprites: Vec<SubpixelSprite>,
    polychrome_sprites: Vec<PolychromeSprite>,
    animations: Vec<SpriteAnimation>,
}

impl Shown {
    fn add(&mut self, piece: &Piece, sheet: &Sheet, covers: &[ContentMask<ScaledPixels>]) {
        // Neither is in what is refitted (`is_refittable`).
        let (mut paths, mut surfaces) = (Vec::new(), Vec::new());
        let output = Output {
            shadows: &mut self.shadows,
            quads: &mut self.quads,
            paths: &mut paths,
            underlines: &mut self.underlines,
            monochrome_sprites: &mut self.monochrome_sprites,
            subpixel_sprites: &mut self.subpixel_sprites,
            polychrome_sprites: &mut self.polychrome_sprites,
            surfaces: &mut surfaces,
            animations: &mut self.animations,
        };
        piece.write(sheet, covers, output);
    }
}

/// `all`: the new ones go in even where they are what is there.
fn moves<T: Listed>(mut old: Vec<T>, mut new: Vec<T>, list: &[T], all: bool) -> Option<Moves<T>> {
    old.sort_by_key(Listed::key);
    new.sort_by_key(Listed::key);
    let mut edits: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut gone = Vec::new();
    for block in old.chunk_by(|one, next| one.key() == next.key()) {
        let at = find_block(list, block.len(), |at| &block[at])?;
        gone.push((block, at..at + block.len()));
    }
    let mut from = 0;
    for block in new.chunk_by(|one, next| one.key() == next.key()) {
        let key = block[0].key();
        let come = from..from + block.len();
        from = come.end;
        match gone.iter().position(|(old, _)| old[0].key() == key) {
            Some(at) => {
                let (old, place) = gone.swap_remove(at);
                let is_same = !all
                    && old.len() == block.len()
                    && old.iter().zip(block).all(|(old, new)| old.draws_same(new));
                if !is_same {
                    edits.push((place, come));
                }
            }
            // None of its kind and order overlaps it (`Scene::raise`):
            // anywhere among those will do.
            None => {
                let at = list.partition_point(|listed| listed.key() <= key);
                edits.push((at..at, come));
            }
        }
    }
    edits.extend(gone.into_iter().map(|(_, place)| (place, 0..0)));
    // Those at one place: by key, and before what goes from there.
    edits.sort_by_key(|(place, _)| (place.start, place.end));
    Some(Moves { edits, new })
}

impl<T: Listed> Moves<T> {
    fn apply(self, list: &mut Vec<T>) {
        for (place, come) in self.edits.into_iter().rev() {
            list.splice(place, self.new[come].iter().copied());
        }
    }

    /// Where what is at `index` will be; `None`: it goes.
    fn moved(&self, index: usize) -> Option<usize> {
        let mut to = index;
        for (place, come) in &self.edits {
            if place.contains(&index) {
                return None;
            }
            if place.end <= index {
                to = to + come.len() - place.len();
            }
        }
        Some(to)
    }

    /// Where the `index`th of the new ones will be, if it is put in.
    fn landed(&self, index: usize) -> Option<usize> {
        let mut added = 0isize;
        for (place, come) in &self.edits {
            if come.contains(&index) {
                return (place.start + index - come.start).checked_add_signed(added);
            }
            added += come.len() as isize - place.len() as isize;
        }
        None
    }
}

/// A primitive, or glyphs drawn as one, as it shows.
struct Shows {
    bounds: Bounds<ScaledPixels>,
    order: i32,
    kind: PrimitiveKind,
}

/// What shows of a part of a piece in `within`.
fn each_shown(
    part: &Piece,
    sheet: &Sheet,
    covers: &[ContentMask<ScaledPixels>],
    within: &Bounds<ScaledPixels>,
    each: &mut dyn FnMut(Shows),
) {
    let writing = part.writing(sheet, covers);
    let by = part.by.unwrap_or_default();
    let range = |at: usize| part.lists[at].start as usize..part.lists[at].end as usize;
    macro_rules! items {
        ($($at:expr => $list:ident, $kind:ident;)*) => {$(
            for item in &sheet.$list[range($at)] {
                if (item.under.reach + by).intersects(within) {
                    let mut written = writing.written(item);
                    let bounds = written.shown();
                    // One with no width shows nothing and is in no list.
                    if !bounds.is_empty() && bounds.intersects(within) {
                        let order = *written.order_mut() as i32;
                        each(Shows { bounds, order, kind: PrimitiveKind::$kind });
                    }
                }
            }
        )*};
    }
    items!(
        0 => shadows, Shadow;
        1 => quads, Quad;
        2 => paths, Path;
        3 => underlines, Underline;
        5 => subpixel_sprites, SubpixelSprite;
        6 => polychrome_sprites, PolychromeSprite;
        7 => surfaces, Surface;
    );
    for run in &sheet.runs[range(4)] {
        let clip = match part.by {
            Some(by) => writing.clip(&run.under, by),
            None => run.clip,
        };
        let bounds = (run.under.reach + by).intersect(&clip.bounds);
        if bounds.intersects(within) {
            each(Shows {
                bounds,
                order: run.order.wrapping_add(part.raise) as i32,
                kind: PrimitiveKind::MonochromeSprite,
            });
        }
    }
}

/// Whether what is painted later, `above`, is drawn over `below`, which it
/// overlaps: `BoundsTree::insert` gives it such an order. Two of one kind
/// that share an order are drawn as they are in their list: `in_place`,
/// whether that is as they are painted.
fn is_over(above: &Shows, below: &Shows, in_place: impl FnOnce() -> bool) -> bool {
    match above.order.cmp(&below.order) {
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Equal => {
            below.kind <= above.kind.max_shared_kind() && (below.kind != above.kind || in_place())
        }
    }
}

/// A path's tiles and a surface's lease belong to their frame, an animation
/// to its scene.
fn is_refittable(piece: &Piece, sheet: &Sheet) -> bool {
    piece.lists[2].is_empty()
        && piece.lists[7].is_empty()
        && !sheet
            .animations
            .iter()
            .any(|(op, _)| piece.ops.contains(op))
}

impl Scene {
    fn sheet(&self, place: u32) -> &Sheet {
        match place {
            FRESH => &self.fresh,
            place => &self.sheets[place as usize],
        }
    }

    /// What is painted before `range` and shows in `within`, and what after.
    fn shown_around(
        &self,
        range: &Range<usize>,
        within: &Bounds<ScaledPixels>,
    ) -> (Vec<Shows>, Vec<Shows>) {
        let (mut below, mut above) = (Vec::new(), Vec::new());
        for piece in &self.pieces {
            if let Some(extent) = &piece.extent
                && !piece.shown(extent, &self.covers).intersects(within)
            {
                continue;
            }
            let sheet = self.sheet(piece.sheet);
            let take = |part: Range<usize>, shown: &mut Vec<Shows>| {
                if piece.start < part.end && part.start < piece.end() {
                    let part = piece.part(sheet, &part, 0);
                    each_shown(&part, sheet, &self.covers, within, &mut |it| shown.push(it));
                }
            };
            take(0..range.start, &mut below);
            take(range.end..self.len, &mut above);
        }
        (below, above)
    }

    /// What to raise `new` by, that takes the place of `old` at `range`, for
    /// what is painted before to be under it and what is painted after over
    /// it. As high as the old was, if that will do.
    fn raise(&self, range: &Range<usize>, old: &[Shows], new: &[Shows]) -> Option<i32> {
        let first = |shows: &[Shows]| shows.iter().map(|it| it.order).min();
        let (Some(first_new), Some(within)) = (
            first(new),
            new.iter()
                .map(|it| it.bounds)
                .reduce(|one, other| one.union(&other)),
        ) else {
            return Some(0);
        };
        let (below, above) = self.shown_around(range, &within);
        let holds = |raise: i32| {
            new.iter().all(|it| {
                let it = Shows {
                    order: it.order + raise,
                    ..*it
                };
                // It goes where the old ones of its order are in their list.
                let in_place = || {
                    old.iter()
                        .any(|old| (old.order, old.kind) == (it.order, it.kind))
                };
                let overlaps = |other: &&Shows| other.bounds.intersects(&it.bounds);
                below
                    .iter()
                    .filter(overlaps)
                    .all(|other| is_over(&it, other, in_place))
                    && above
                        .iter()
                        .filter(overlaps)
                        .all(|other| is_over(other, &it, in_place))
            })
        };
        let over_all = below.iter().map(|it| it.order).max().unwrap_or(0) + 1;
        let as_before = first(old).map(|first_old| first_old - first_new);
        as_before
            .into_iter()
            .chain([over_all - first_new])
            .find(|raise| holds(*raise))
    }

    /// How what `drawn` has at `new`, drawn apart, takes the place of the
    /// operations at `range`, as many. `masks` and `new_masks` are the ones
    /// pushed while each was painted, one for one the same.
    pub(crate) fn refit(
        &self,
        range: Range<usize>,
        masks: Range<usize>,
        drawn: &mut Scene,
        new: Range<usize>,
        new_masks: Range<usize>,
    ) -> Option<Refit> {
        if range.len() != new.len() || !drawn.animations.is_empty() {
            return None;
        }
        drawn.close_fresh();
        let mut old: Vec<Piece> = self.parts(range.clone(), range.start).collect();
        let mut pieces: Vec<Piece> = drawn.parts(new, range.start).collect();
        let is_refittable = old.iter().all(|it| is_refittable(it, self.sheet(it.sheet)))
            && pieces
                .iter()
                .all(|it| is_refittable(it, drawn.sheet(it.sheet)));
        if !is_refittable {
            return None;
        }

        // The mask around it is the one of what it painted under no other.
        // A mask's id is one more than its place.
        let is_around = |id: MaskId, inside: &Range<usize>| {
            (id as usize)
                .checked_sub(1)
                .is_none_or(|at| !inside.contains(&at))
        };
        let around = old.iter().find_map(|piece| {
            let mut unders = self.sheet(piece.sheet).unders(&piece.lists);
            unders.find_map(|under| {
                Some(piece.masks.id(under.mask)).filter(|id| is_around(*id, &masks))
            })
        });
        let everywhere = self
            .covers
            .first()
            .map_or_else(Default::default, |it| it.bounds);
        let (mut were, mut are) = (Vec::new(), Vec::new());
        for piece in &old {
            let sheet = self.sheet(piece.sheet);
            each_shown(piece, sheet, &self.covers, &everywhere, &mut |it| {
                were.push(it)
            });
        }
        for piece in &mut pieces {
            let sheet = drawn.sheet(piece.sheet);
            let is_known = around.is_some()
                || !sheet
                    .unders(&piece.lists)
                    .any(|under| is_around(piece.masks.id(under.mask), &new_masks));
            if !is_known {
                return None;
            }
            let around = around.unwrap_or_default();
            piece.masks = piece.masks.then(&new_masks, masks.start, around);
            piece.extent = Extent::of(sheet, &piece.lists, &piece.masks);
            each_shown(piece, sheet, &self.covers, &everywhere, &mut |it| {
                are.push(it)
            });
        }
        let raise = self.raise(&range, &were, &are)?;
        for piece in &mut pieces {
            piece.raise = piece.raise.wrapping_add(raise as DrawOrder);
        }

        let (mut was, mut now) = (Shown::default(), Shown::default());
        for piece in &mut old {
            let sheet = self.sheet(piece.sheet);
            piece.extent = Extent::of(sheet, &piece.lists, &piece.masks);
            was.add(piece, sheet, &self.covers);
        }
        for piece in &mut pieces {
            now.add(piece, drawn.sheet(piece.sheet), &self.covers);
            if piece.sheet != FRESH {
                let sheet = &drawn.sheets[piece.sheet as usize];
                let place = self.sheets.iter().position(|it| Rc::ptr_eq(it, sheet))?;
                piece.sheet = place as u32;
            }
        }
        let ends_fade = self.caret.as_ref().is_some_and(|fade| {
            let is_in = |piece: &Piece| piece.ops.contains(&fade.operation);
            old.iter()
                .any(|piece| piece.sheet as usize == fade.sheet && is_in(piece))
        });
        let fades = drawn.caret.is_some();
        let quads = moves(was.quads, now.quads, &self.quads, fades)?;
        let caret = match drawn.caret.as_ref().and_then(|fade| fade.quad) {
            Some(quad) => {
                let quad = &drawn.quads[quad];
                let mut same = (quads.new.iter().enumerate())
                    .filter(|(_, new)| new.area() == quad.area() && new.draws_same(quad))
                    .map(|(at, _)| at);
                Some(same.next().filter(|_| same.next().is_none())?)
            }
            None => None,
        };
        Some(Refit {
            at: range,
            pieces,
            shadows: moves(was.shadows, now.shadows, &self.shadows, false)?,
            quads,
            underlines: moves(was.underlines, now.underlines, &self.underlines, false)?,
            monochrome_sprites: moves(
                was.monochrome_sprites,
                now.monochrome_sprites,
                &self.monochrome_sprites,
                false,
            )?,
            subpixel_sprites: moves(
                was.subpixel_sprites,
                now.subpixel_sprites,
                &self.subpixel_sprites,
                false,
            )?,
            polychrome_sprites: moves(
                was.polychrome_sprites,
                now.polychrome_sprites,
                &self.polychrome_sprites,
                false,
            )?,
            caret,
            ends_fade,
        })
    }

    /// Put in what `refit` found of `drawn`.
    pub(crate) fn put_refit(&mut self, mut refit: Refit, drawn: &mut Scene) {
        self.caret.take_if(|_| refit.ends_fade);
        if let Some(fade) = &mut self.caret {
            match fade.quad.and_then(|quad| refit.quads.moved(quad)) {
                Some(quad) => fade.quad = Some(quad),
                None => self.caret = None,
            }
        }
        let place = self.sheets.len() as u32;
        let mut own = Sheet::default();
        for piece in &mut refit.pieces {
            if piece.sheet != FRESH {
                continue;
            }
            let ops = piece.ops.clone();
            piece.move_to(&drawn.fresh, &mut own);
            piece.sheet = place;
            let fades = |fade: &mut CaretFade| ops.contains(&fade.operation);
            if let Some(landed) = refit.caret.and_then(|at| refit.quads.landed(at))
                && let Some(mut fade) = drawn.caret.take_if(fades)
            {
                fade.operation = fade.operation - ops.start + piece.ops.start;
                fade.sheet = place as usize;
                fade.quad = Some(landed);
                self.caret = Some(fade);
            }
        }
        if own.ops > 0 {
            self.sheets.push(Rc::new(own));
        }
        self.replace_pieces(refit.at, refit.pieces);
        refit.shadows.apply(&mut self.shadows);
        refit.quads.apply(&mut self.quads);
        refit.underlines.apply(&mut self.underlines);
        refit.monochrome_sprites.apply(&mut self.monochrome_sprites);
        refit.subpixel_sprites.apply(&mut self.subpixel_sprites);
        refit.polychrome_sprites.apply(&mut self.polychrome_sprites);
        self.find_animated();
    }
}
