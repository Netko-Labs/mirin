//! mirin: what a retained subtree drew alone, put in the place of its last
//! drawing in the last frame's lists (`super::Window::patch_frame`), where
//! it has as much in each.

use super::*;

/// The masks pushed while it was painted.
fn masks(range: &Range<PaintIndex>) -> Range<usize> {
    range.start.content_masks_index..range.end.content_masks_index
}

impl Window {
    /// Whether what the spot prepainted has as much in each list as what it
    /// is to take the place of.
    pub(super) fn prepaint_fits(&self, spot: &Spot) -> bool {
        let counts = |range: &Range<PrepaintStateIndex>| {
            [
                range.end.hitboxes_index - range.start.hitboxes_index,
                range.end.content_masks_index - range.start.content_masks_index,
                range.end.dispatch_tree_index - range.start.dispatch_tree_index,
            ]
        };
        counts(&spot.prepaint) == counts(&spot.new_prepaint) && {
            let old = spot.prepaint.start.hitboxes_index..spot.prepaint.end.hitboxes_index;
            let new = spot.new_prepaint.start.hitboxes_index..spot.new_prepaint.end.hitboxes_index;
            let old = &self.rendered_frame.hitbox_masks[old];
            let new = &self.next_frame.hitbox_masks[new];
            let same = same_mask(spot);
            let inside = |range: &Range<PrepaintStateIndex>| {
                range.start.content_masks_index..range.end.content_masks_index
            };
            old.iter().zip(new).all(|(old, new)| same(*old, *new))
                && self.masks_fit(inside(&spot.prepaint), inside(&spot.new_prepaint), spot)
        }
    }

    fn masks_fit(&self, old: Range<usize>, new: Range<usize>, spot: &Spot) -> bool {
        let same = same_mask(spot);
        self.rendered_frame.content_masks[old]
            .iter()
            .zip(&self.next_frame.content_masks[new])
            .all(|(old, new)| old.given == new.given && same(old.parent, new.parent))
    }

    /// Whether what the spot painted, but for the scene, has as much in each
    /// list as what it is to take the place of.
    pub(super) fn paint_fits(&self, spot: &Spot) -> bool {
        let counts = |range: &Range<PaintIndex>| {
            [
                range.end.content_masks_index - range.start.content_masks_index,
                range.end.mouse_listeners_index - range.start.mouse_listeners_index,
                range.end.cursor_styles_index - range.start.cursor_styles_index,
                range.end.input_handlers_index - range.start.input_handlers_index,
                #[cfg(any(test, feature = "test-support"))]
                {
                    range.end.debug_bounds_index - range.start.debug_bounds_index
                },
            ]
        };
        let tabs =
            |range: &Range<PaintIndex>| range.start.tab_handle_index..range.end.tab_handle_index;
        let nodes = |range: &Range<PrepaintStateIndex>| {
            range.start.dispatch_tree_index..range.end.dispatch_tree_index
        };
        let (last, next) = (&self.rendered_frame, &self.next_frame);
        counts(&spot.paint) == counts(&spot.new_paint)
            && self.masks_fit(masks(&spot.paint), masks(&spot.new_paint), spot)
            && last
                .tab_stops
                .matches(tabs(&spot.paint), &next.tab_stops, tabs(&spot.new_paint))
            && last.dispatch_tree.focuses_as(
                nodes(&spot.prepaint),
                &next.dispatch_tree,
                spot.new_prepaint.start.dispatch_tree_index,
            )
    }

    /// Where what the spot painted goes in the last frame's scene, if all it
    /// painted has a place there.
    pub(super) fn scene_fits(&mut self, spot: &Spot) -> Option<crate::scene::Fitted> {
        self.rendered_frame.scene.fit(
            spot.paint.start.scene_index..spot.paint.end.scene_index,
            &mut self.next_frame.scene,
            spot.new_paint.start.scene_index..spot.new_paint.end.scene_index,
            same_mask(spot),
        )
    }

    /// The same for a live one, whose primitives are others or elsewhere.
    pub(super) fn scene_refits(&mut self, spot: &Spot) -> Option<crate::scene::Refit> {
        self.rendered_frame.scene.refit(
            spot.paint.start.scene_index..spot.paint.end.scene_index,
            masks(&spot.paint),
            &mut self.next_frame.scene,
            spot.new_paint.start.scene_index..spot.new_paint.end.scene_index,
            masks(&spot.new_paint),
        )
    }

    /// Put what the spot drew, found to fit, in the last frame's lists.
    pub(super) fn put_spot(&mut self, spot: &Spot) {
        fn put<T>(old: &mut [T], at: Range<usize>, new: &mut [T], from: usize) {
            let len = at.len();
            old[at].swap_with_slice(&mut new[from..from + len]);
        }
        let (last, next) = (&mut self.rendered_frame, &mut self.next_frame);
        let (old, new) = (&spot.prepaint, &spot.new_prepaint);
        last.dispatch_tree.patch_nodes(
            old.start.dispatch_tree_index..old.end.dispatch_tree_index,
            &mut next.dispatch_tree,
            new.start.dispatch_tree_index,
        );
        let (old, new) = (&spot.paint, &spot.new_paint);
        put(
            &mut last.mouse_listeners,
            old.start.mouse_listeners_index..old.end.mouse_listeners_index,
            &mut next.mouse_listeners,
            new.start.mouse_listeners_index,
        );
        put(
            &mut last.cursor_styles,
            old.start.cursor_styles_index..old.end.cursor_styles_index,
            &mut next.cursor_styles,
            new.start.cursor_styles_index,
        );
        #[cfg(any(test, feature = "test-support"))]
        {
            put(
                &mut last.debug_bounds_records,
                old.start.debug_bounds_index..old.end.debug_bounds_index,
                &mut next.debug_bounds_records,
                new.start.debug_bounds_index,
            );
            last.debug_bounds.extend(next.debug_bounds.drain());
        }
    }
}

/// Whether a mask of the last frame and one of the next, each what the spot
/// drew something under, are the same: pushed in the same turn inside it, or
/// the one around it (none, in the next).
fn same_mask(spot: &Spot) -> impl Fn(MaskId, MaskId) -> bool {
    let turns = |start: usize, end: usize| {
        move |id: MaskId| {
            let index = (id as usize).checked_sub(1)?;
            (start..end).contains(&index).then(|| index - start)
        }
    };
    let old_prepaint = turns(
        spot.prepaint.start.content_masks_index,
        spot.prepaint.end.content_masks_index,
    );
    let new_prepaint = turns(
        spot.new_prepaint.start.content_masks_index,
        spot.new_prepaint.end.content_masks_index,
    );
    let old_paint = turns(
        spot.paint.start.content_masks_index,
        spot.paint.end.content_masks_index,
    );
    let new_paint = turns(
        spot.new_paint.start.content_masks_index,
        spot.new_paint.end.content_masks_index,
    );
    move |old, new| {
        let inside = |id| (old_prepaint(id), old_paint(id));
        inside(old) == (new_prepaint(new), new_paint(new))
    }
}
