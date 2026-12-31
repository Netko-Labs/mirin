//! mirin: a drawing under the pointer that moves (a list scrolled under a
//! pointer at rest). What it draws and hears for the pointer is decided from
//! which of its hitboxes are hovered, so moved so that the pointer is over
//! the same ones it is what drawing it there gives, and is copied. Before,
//! the row and the card under the pointer were drawn anew on every frame of
//! a scroll.

use std::ops::Range;

use smallvec::SmallVec;

use crate::{
    Bounds, HitboxBehavior, HitboxId, Pixels, Point, PrepaintStateIndex, Window, window::Frame,
};

use super::{Grid, plan::Drawn};

/// The hovered hitboxes of a drawing, in the order they were put down.
pub(super) type Pointed = SmallVec<[HitboxId; 2]>;

fn contains(extent: Option<Bounds<Pixels>>, pointer: Point<Pixels>) -> bool {
    extent.is_some_and(|extent| extent.contains(&pointer))
}

impl Window {
    /// The hitboxes of a drawing just painted into the next frame that are
    /// hovered there.
    pub(super) fn hovered_in(
        &self,
        range: &Range<PrepaintStateIndex>,
        extent: Option<Bounds<Pixels>>,
    ) -> Pointed {
        self.hovered_of(&self.next_frame, range, extent)
    }

    /// The same of a drawing in `frame`.
    pub(super) fn hovered_of(
        &self,
        frame: &Frame,
        range: &Range<PrepaintStateIndex>,
        extent: Option<Bounds<Pixels>>,
    ) -> Pointed {
        if !contains(extent, self.mouse_position()) {
            return Pointed::default();
        }
        frame.hitboxes[range.start.hitboxes_index..range.end.hitboxes_index]
            .iter()
            .filter(|hitbox| hitbox.id.is_hovered(self))
            .map(|hitbox| hitbox.id)
            .collect()
    }

    /// Whether `drawn`, moved `by` device pixels under the mask `mask`, has
    /// the pointer over the hitboxes that were hovered when it was painted.
    pub(super) fn hovers_same(&self, drawn: &Drawn, by: Point<f32>, mask: Bounds<Pixels>) -> bool {
        let Some(range) = &drawn.prepaint else {
            return false;
        };
        if !self.hovers_by_pointer() || drawn.recorded.is_none_or(|recorded| recorded.pointed) {
            return false;
        }
        let now = self.mouse_position();
        let mut expected = drawn.pointed.iter();
        if mask.contains(&now) {
            let frame = &self.rendered_frame;
            let grid = Grid::new(self.scale_factor());
            let within = |bounds| grid.moved_bounds(bounds, by).contains(&now);
            let own = range.start.content_masks_index..range.end.content_masks_index;
            let hitboxes = range.start.hitboxes_index..range.end.hitboxes_index;
            let masks = frame.hitbox_masks.get(hitboxes.clone()).unwrap_or_default();
            if masks.len() != hitboxes.len() {
                return false;
            }
            for (hitbox, id) in frame.hitboxes[hitboxes].iter().zip(masks) {
                if !within(hitbox.bounds) {
                    continue;
                }
                let mut id = *id as usize;
                let mut shows = true;
                while let Some(index) = id.checked_sub(1).filter(|index| own.contains(index)) {
                    let node = &frame.content_masks[index];
                    shows &= within(node.given);
                    id = node.parent as usize;
                }
                if !shows {
                    continue;
                }
                // One that blocks what is behind it: asked of the frame only.
                if hitbox.behavior != HitboxBehavior::Normal || expected.next() != Some(&hitbox.id)
                {
                    return false;
                }
            }
        }
        expected.next().is_none()
    }

    /// `drawn` was copied into the next frame under the pointer: when what is
    /// hovered there is not what it was painted for after all (something now
    /// covers it, or no longer does), it is drawn again in the frame after.
    pub(super) fn check_pointed(&self, drawn: &Drawn, view: crate::EntityId) {
        let (Some(range), Some(recorded)) = (&drawn.prepaint, &drawn.recorded) else {
            return;
        };
        if self.hovered_in(range, recorded.extent) != drawn.pointed {
            self.on_next_frame(move |_, cx| cx.notify(view));
        }
    }
}
