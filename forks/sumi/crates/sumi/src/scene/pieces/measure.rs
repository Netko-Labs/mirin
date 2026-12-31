//! mirin: which masks a piece is under, and what its primitives add up to.

use super::super::{
    Bounds, DrawOrder, MaskId, PrimitiveKind, ScaledPixels,
    sheet::{Lists, Sheet, Under},
};
use std::ops::Range;

/// Where the masks of a piece, numbered as in the frame it was drawn in, are
/// in this one's list: those pushed inside it `shift` on, any other one the
/// mask around it.
#[derive(Clone, Copy)]
pub(in crate::scene) struct Masks {
    first: MaskId,
    end: MaskId,
    shift: u32,
    pub(super) outer: MaskId,
}

impl Masks {
    pub(super) const AS_DRAWN: Self = Self {
        first: 0,
        end: MaskId::MAX,
        shift: 0,
        outer: 0,
    };

    fn is_inside(&self, id: MaskId) -> bool {
        self.first <= id && id < self.end
    }

    pub(in crate::scene) fn id(&self, id: MaskId) -> MaskId {
        match self.is_inside(id) {
            true => id.wrapping_add(self.shift),
            false => self.outer,
        }
    }

    /// Then copied with the masks `old` of its frame's list (from 0), which
    /// are in this one's from `new_start`, under `outer`.
    pub(super) fn then(self, old: &Range<usize>, new_start: usize, outer: MaskId) -> Self {
        // A mask's id is one more than its place.
        let (from, to) = (old.start as MaskId + 1, old.end as MaskId + 1);
        let further = (new_start as u32).wrapping_sub(old.start as u32);
        let was = |id: MaskId| {
            (i64::from(id) - i64::from(self.shift as i32)).clamp(0, MaskId::MAX.into()) as MaskId
        };
        let first = self.first.max(was(from));
        Self {
            first,
            end: self.end.min(was(to)).max(first),
            shift: self.shift.wrapping_add(further),
            outer: match from <= self.outer && self.outer < to {
                true => self.outer.wrapping_add(further),
                false => outer,
            },
        }
    }
}

/// What a piece's primitives add up to, as they are in its sheet.
#[derive(Clone, Copy)]
pub(super) struct Extent {
    pub(super) bounds: Bounds<ScaledPixels>,
    pub(super) first: DrawOrder,
    pub(super) last: DrawOrder,
    /// The least kind its first primitives can share a draw order with, and
    /// the highest among its last (`BoundsTree::insert_spanning`).
    pub(super) share: PrimitiveKind,
    pub(super) top: PrimitiveKind,
    /// None is under a mask pushed inside the piece.
    pub(super) is_plain: bool,
}

impl Extent {
    pub(super) fn of(sheet: &Sheet, lists: &Lists, masks: &Masks) -> Option<Self> {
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
        let mut extent: Option<Self> = None;
        let mut add = |under: &Under, order: DrawOrder, kind: PrimitiveKind| {
            let share = kind.max_shared_kind();
            let is_plain = !masks.is_inside(under.mask);
            let Some(extent) = &mut extent else {
                extent = Some(Self {
                    bounds: under.reach,
                    first: order,
                    last: order,
                    share,
                    top: kind,
                    is_plain,
                });
                return;
            };
            extent.bounds = extent.bounds.union(&under.reach);
            extent.is_plain &= is_plain;
            if order < extent.first {
                (extent.first, extent.share) = (order, share);
            } else if order == extent.first {
                extent.share = extent.share.min(share);
            }
            if order > extent.last {
                (extent.last, extent.top) = (order, kind);
            } else if order == extent.last {
                extent.top = extent.top.max(kind);
            }
        };
        macro_rules! add_items {
            ($($at:expr => $list:ident),*) => {$(
                for item in &sheet.$list[lists[$at].start as usize..lists[$at].end as usize] {
                    add(&item.under, item.primitive.order, KINDS[$at]);
                }
            )*};
        }
        add_items!(
            0 => shadows, 1 => quads, 2 => paths, 3 => underlines,
            5 => subpixel_sprites, 6 => polychrome_sprites, 7 => surfaces
        );
        for run in &sheet.runs[lists[4].start as usize..lists[4].end as usize] {
            add(&run.under, run.order, KINDS[4]);
        }
        extent
    }
}
