//! mirin: a drawing out of any frame, and back (`elements::retained::parked`).

use super::super::{MaskId, Scene, sheet::Sheet};
use super::{Piece, SMALL_SHEET};
use std::{ops::Range, rc::Rc};

/// Operations out of any scene (`elements::retained::parked`), their masks
/// numbered within their own from 1 (0: the one around them).
#[derive(Default)]
pub(crate) struct ParkedPieces {
    len: usize,
    pieces: Vec<(Rc<Sheet>, Piece)>,
}

impl Scene {
    /// The operations `range` of this finished scene, to be kept out of any
    /// frame; `masks`: the ones pushed inside them, in its frame's list.
    pub(crate) fn park(&self, range: Range<usize>, masks: &Range<usize>) -> ParkedPieces {
        let mut parked = ParkedPieces {
            len: range.len(),
            pieces: Vec::new(),
        };
        self.each_part(&range, |sheet, mut part| {
            part.masks = part.masks.then(masks, 0, 0);
            let kept = part.ops.end - part.ops.start;
            let sheet = match sheet.ops > SMALL_SHEET && sheet.ops / 4 > kept {
                true => {
                    let mut own = Sheet::default();
                    part.move_to(sheet, &mut own);
                    Rc::new(own)
                }
                false => sheet.clone(),
            };
            parked.pieces.push((sheet, part));
        });
        parked
    }

    /// Puts parked operations at its end; `masks`: where theirs start in its
    /// frame's list. They are only there to be copied from.
    pub(crate) fn unpark(&mut self, parked: ParkedPieces, masks: usize) {
        for (sheet, mut piece) in parked.pieces {
            piece.start += self.len;
            piece.sheet = self.sheets.len() as u32;
            piece.masks = piece.masks.then(&(0..MaskId::MAX as usize - 1), masks, 0);
            self.sheets.push(sheet);
            self.pieces.push(piece);
        }
        self.len += parked.len;
    }

    /// What the operations `range` of this finished scene count toward what
    /// may be parked: primitives, each glyph one.
    pub(crate) fn parking_cost(&self, range: Range<usize>) -> usize {
        let mut cost = 0;
        self.each_part(&range, |sheet, part| {
            cost += part.lists.iter().map(ExactSizeIterator::len).sum::<usize>();
            let runs = part.lists[4].start as usize..part.lists[4].end as usize;
            cost += sheet.runs[runs]
                .iter()
                .map(|run| run.glyphs.len())
                .sum::<usize>();
        });
        cost
    }
}
