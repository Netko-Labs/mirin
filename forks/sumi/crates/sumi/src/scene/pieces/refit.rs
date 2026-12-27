//! mirin: a subtree's new drawing in the place of its old one in a finished
//! scene, where it draws other primitives than that did, or elsewhere
//! (`Retained::live`; `patch.rs` is for one that draws the same). The old
//! ones are taken out of the sorted lists. The new ones keep their draw
//! orders among themselves, raised above all that is painted before the
//! subtree under them; anything painted after it there must be above those,
//! or a whole frame is drawn.
// conventions: >300 lines — what is found and where it is put are one argument; split when next touched

use super::super::{
    MonochromeSprite, PolychromeSprite, Quad, Shadow, SpriteAnimation, SubpixelSprite, Underline,
    caret::CaretFade,
    patch::{Listed, find_block},
    sheet::{Item, Placed},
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
            // Nothing it overlaps has its order: anywhere among those will do.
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

/// The draw orders of what overlaps `shown` of a part of a piece.
fn orders_over(
    part: &Piece,
    sheet: &Sheet,
    covers: &[ContentMask<ScaledPixels>],
    shown: &Bounds<ScaledPixels>,
    each: &mut dyn FnMut(i32),
) {
    let writing = part.writing(sheet, covers);
    let by = part.by.unwrap_or_default();
    let range = |at: usize| part.lists[at].start as usize..part.lists[at].end as usize;
    fn items<T: Placed>(
        items: &[Item<T>],
        writing: &Writing,
        by: Point<ScaledPixels>,
        shown: &Bounds<ScaledPixels>,
        each: &mut dyn FnMut(i32),
    ) {
        for item in items {
            if (item.under.reach + by).intersects(shown) {
                let mut written = writing.written(item);
                if written.shown().intersects(shown) {
                    each(*written.order_mut() as i32);
                }
            }
        }
    }
    items(&sheet.shadows[range(0)], &writing, by, shown, each);
    items(&sheet.quads[range(1)], &writing, by, shown, each);
    items(&sheet.paths[range(2)], &writing, by, shown, each);
    items(&sheet.underlines[range(3)], &writing, by, shown, each);
    items(&sheet.subpixel_sprites[range(5)], &writing, by, shown, each);
    items(
        &sheet.polychrome_sprites[range(6)],
        &writing,
        by,
        shown,
        each,
    );
    items(&sheet.surfaces[range(7)], &writing, by, shown, each);
    for run in &sheet.runs[range(4)] {
        let clip = match part.by {
            Some(by) => writing.clip(&run.under, by),
            None => run.clip,
        };
        if (run.under.reach + by)
            .intersect(&clip.bounds)
            .intersects(shown)
        {
            each(run.order.wrapping_add(part.raise) as i32);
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

    /// The greatest draw order of what is painted before `range` and shows
    /// in `shown`, and the least of what is painted after.
    fn orders_around(
        &self,
        range: &Range<usize>,
        shown: &Bounds<ScaledPixels>,
    ) -> (Option<i32>, Option<i32>) {
        let (mut below, mut above) = (None, None);
        for piece in &self.pieces {
            if let Some(extent) = &piece.extent
                && !piece.shown(extent, &self.covers).intersects(shown)
            {
                continue;
            }
            let sheet = self.sheet(piece.sheet);
            let over = |within: Range<usize>, each: &mut dyn FnMut(i32)| {
                if piece.start < within.end && within.start < piece.end() {
                    let part = piece.part(sheet, &within, 0);
                    orders_over(&part, sheet, &self.covers, shown, each);
                }
            };
            over(0..range.start, &mut |order| below = below.max(Some(order)));
            over(range.end..self.len, &mut |order| {
                above = Some(above.map_or(order, |least: i32| least.min(order)))
            });
        }
        (below, above)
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
        let mut shown: Option<Bounds<ScaledPixels>> = None;
        let mut span: Option<(i32, i32)> = None;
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
            let Some(extent) = &piece.extent else {
                continue;
            };
            let shows = piece.shown(extent, &self.covers);
            if !shows.is_empty() {
                shown = Some(shown.map_or(shows, |shown| shown.union(&shows)));
                let first = extent.first.wrapping_add(piece.raise) as i32;
                let last = extent.last.wrapping_add(piece.raise) as i32;
                span = Some(span.map_or((first, last), |(least, most)| {
                    (least.min(first), most.max(last))
                }));
            }
        }

        if let Some((shown, (first, last))) = shown.zip(span) {
            let (below, above) = self.orders_around(&range, &shown);
            let raise = below.map_or(1, |below| below + 1) - first;
            if above.is_some_and(|above| above <= last + raise) {
                return None;
            }
            for piece in &mut pieces {
                piece.raise = piece.raise.wrapping_add(raise as DrawOrder);
            }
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
        })
    }

    /// Put in what `refit` found of `drawn`.
    pub(crate) fn put_refit(&mut self, mut refit: Refit, drawn: &mut Scene) {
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
