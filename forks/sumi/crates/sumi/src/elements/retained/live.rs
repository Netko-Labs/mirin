//! mirin: a retained subtree that takes focus, keys or text input
//! ([`super::Retained::live`]): built in every whole frame, and between them
//! drawn over its last drawing when only it was notified
//! (`Window::patch_frame`, `docs/metal/patch-frame.md`). Its elements get
//! nodes of their own each time, laid out alone in the box the last ones
//! have (`TaffyLayoutEngine::lay_out_as`).

use crate::{AnyElement, App, EntityId, Window};

use super::{Build, RetainedState, build_layout};

/// How many operations a live subtree's drawing may grow by before a whole
/// frame draws it: a caret, a selection's lines.
pub(super) const ROOM: usize = 16;

impl RetainedState {
    /// Build its element anew and lay it out where the last one is, if it
    /// takes the same place there and moves nothing around it.
    pub(super) fn build_in_place(
        &mut self,
        build: &Build,
        view: EntityId,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let (element, root, owned) =
            window.with_rendered_view(view, |window| build_layout(build, true, window, cx));
        if !window.lay_out_as(root, self.root, cx) {
            self.released.borrow_mut().extend(owned);
            return None;
        }
        self.root = root;
        self.made = window.layout_engine_mut().epoch();
        let last = std::mem::replace(&mut self.owned, owned);
        self.released.borrow_mut().extend(last);
        Some(element)
    }
}
