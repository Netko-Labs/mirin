//! mirin: a scene is a list of pieces, each a stretch of a sheet: this
//! frame's own (`Scene::fresh`) or an earlier one's, with how far it moved,
//! what its draw orders are raised by and which masks it is under here. A
//! retained subtree copied is its pieces copied, whatever they hold; its
//! primitives are touched once, to write what the renderer reads.
//!
//! A scene's operations are counted through its pieces, so a retained
//! subtree's place in them (`PaintIndex::scene_index`) stays its place in
//! whatever is copied around it.

use super::{
    Bounds, ContentMask, DrawOrder, MaskId, Point, ScaledPixels, Scene,
    sheet::{Lists, NONE, Sheet},
};
use measure::{Extent, Masks};
use std::{ops::Range, rc::Rc};

mod copy;
mod measure;
mod parking;
#[cfg(test)]
mod tests;
mod write;

pub(crate) use parking::ParkedPieces;

/// The sheet of the frame being drawn, until it is finished.
const FRESH: u32 = u32::MAX;

/// Sheets smaller than this are kept whole for whatever is left of them.
const SMALL_SHEET: u32 = 512;

#[derive(Clone)]
pub(super) struct Piece {
    /// Its first operation in the scene.
    start: usize,
    sheet: u32,
    ops: Range<u32>,
    lists: Lists,
    /// How far from where it was drawn it is, in device pixels (whole ones);
    /// `None` until it moves, and its primitives' masks are as they were.
    by: Option<Point<ScaledPixels>>,
    /// Added to the draw orders in its sheet, wrapping: one that shows
    /// nothing may be under every order there is.
    raise: DrawOrder,
    masks: Masks,
    /// `None`: not asked yet, or it holds no primitive.
    extent: Option<Extent>,
}

impl Piece {
    fn end(&self) -> usize {
        self.start + (self.ops.end - self.ops.start) as usize
    }

    /// The operations `range` of its scene that are in it, moved to `start`.
    fn part(&self, sheet: &Sheet, range: &Range<usize>, start: usize) -> Self {
        let from = self.ops.start + range.start.saturating_sub(self.start) as u32;
        let to = self.ops.end - self.end().saturating_sub(range.end) as u32;
        let mut part = self.clone();
        part.start = start + self.start.saturating_sub(range.start);
        if (from..to) != self.ops {
            part.ops = from..to;
            part.lists = sheet.find(&part.ops, &self.lists);
            part.extent = None;
        }
        part
    }

    fn shown(&self, extent: &Extent, covers: &[ContentMask<ScaledPixels>]) -> Bounds<ScaledPixels> {
        let around = &covers[self.masks.outer as usize].bounds;
        (extent.bounds + self.by.unwrap_or_default()).intersect(around)
    }

    fn move_to(&mut self, from: &Sheet, to: &mut Sheet) {
        let start = to.ops;
        self.lists = to.extend(from, &self.ops, &self.lists);
        self.ops = start..to.ops;
    }
}

/// mirin: a drawing copied (`Scene::replay_placed`): the masks pushed inside
/// it, where they were in last frame's list and are in this one's, and how far
/// it moved, in device pixels (whole ones).
#[derive(Clone)]
pub(crate) struct Placing {
    pub(crate) old_masks: Range<usize>,
    pub(crate) new_masks: usize,
    /// The mask around it here.
    pub(crate) outer: MaskId,
    pub(crate) by: Option<Point<ScaledPixels>>,
    /// Whoever copies the drawing takes in how far it reaches itself, from
    /// what was recorded when it was drawn (`Window::absorb_retained`): a
    /// subtree being drawn anew around it need not be told again primitive
    /// by primitive (`SceneReach::take_in`).
    pub(crate) absorbed: bool,
}

impl Scene {
    /// Ends the piece that what is drawn anew goes into, if it has any.
    fn close_fresh(&mut self) {
        let ends = self.fresh.ends();
        if self.fresh.ops > self.fresh_from {
            self.pieces.push(Piece {
                start: self.fresh_start,
                sheet: FRESH,
                ops: self.fresh_from..self.fresh.ops,
                lists: std::array::from_fn(|at| self.fresh_lists[at]..ends[at]),
                by: None,
                raise: 0,
                masks: Masks::AS_DRAWN,
                extent: None,
            });
        }
        self.fresh_from = self.fresh.ops;
        self.fresh_lists = ends;
        self.fresh_start = self.len;
    }

    /// The place here of a sheet of `prev`.
    fn take_sheet(&mut self, prev: &[Rc<Sheet>], sheet: u32) -> u32 {
        let from = &prev[sheet as usize];
        if self.sheet_places.len() < prev.len() {
            self.sheet_places.resize(prev.len(), NONE);
        }
        let known = self.sheet_places[sheet as usize];
        if let Some(there) = self.sheets.get(known as usize)
            && Rc::ptr_eq(there, from)
        {
            return known;
        }
        let place = self.sheets.len() as u32;
        self.sheets.push(from.clone());
        self.sheet_places[sheet as usize] = place;
        place
    }

    /// Hands what is drawn anew over to its pieces, and lets go of sheets
    /// little is left of: that little goes into one of its own, so what a
    /// scene keeps alive stays within a few times what is in it.
    pub(super) fn finish_pieces(&mut self) {
        self.close_fresh();
        if self.fresh.ops > 0 {
            let place = self.sheets.len() as u32;
            self.sheets.push(Rc::new(std::mem::take(&mut self.fresh)));
            for piece in &mut self.pieces {
                if piece.sheet == FRESH {
                    piece.sheet = place;
                }
            }
        }
        let mut used = vec![0u32; self.sheets.len()];
        for piece in &self.pieces {
            used[piece.sheet as usize] += piece.ops.end - piece.ops.start;
        }
        for (place, used) in used.into_iter().enumerate() {
            let sheet = self.sheets[place].clone();
            if sheet.ops <= SMALL_SHEET || sheet.ops / 4 <= used {
                continue;
            }
            let mut left = Sheet::default();
            for piece in &mut self.pieces {
                if piece.sheet == place as u32 {
                    piece.move_to(&sheet, &mut left);
                }
            }
            self.sheets[place] = Rc::new(left);
        }
    }

    /// Empties it; the lists of a sheet nothing else holds are used again.
    pub(super) fn clear_pieces(&mut self) {
        self.pieces.clear();
        self.len = 0;
        self.fresh_start = 0;
        self.fresh_from = 0;
        self.fresh_lists = Default::default();
        self.covers.clear();
        self.fresh.clear();
        for sheet in self.sheets.drain(..) {
            if self.fresh.quads.capacity() == 0
                && let Ok(mut sheet) = Rc::try_unwrap(sheet)
            {
                sheet.clear();
                self.fresh = sheet;
            }
        }
    }

    fn each_part(&self, range: &Range<usize>, mut each: impl FnMut(&Rc<Sheet>, Piece)) {
        let first = self
            .pieces
            .partition_point(|piece| piece.end() <= range.start);
        for piece in &self.pieces[first..] {
            if piece.start >= range.end {
                break;
            }
            let sheet = &self.sheets[piece.sheet as usize];
            each(sheet, piece.part(sheet, range, 0));
        }
    }

    /// A mask was pushed, or copied with a drawing: what it lets through.
    pub(crate) fn push_cover(&mut self, cover: ContentMask<ScaledPixels>) {
        self.cover_window();
        self.covers.push(cover);
    }

    /// What drawing under no mask lets through: the window.
    pub(crate) fn set_window_cover(&mut self, cover: ContentMask<ScaledPixels>) {
        self.cover_window();
        self.covers[0] = cover;
    }

    /// A mask's id is its place in `covers`: the first is the window's.
    fn cover_window(&mut self) {
        if self.covers.is_empty() {
            self.covers.push(ContentMask::default());
        }
    }
}
