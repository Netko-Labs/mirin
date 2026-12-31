//! For tests of the frames a window draws: an accessibility tree kept across
//! them, against one made from nothing.

use std::sync::Mutex;

use super::{published::Published, tree};
use crate::window::RootView;

#[derive(Default)]
pub(crate) struct KeptAcross {
    published: Published,
    targets: Mutex<tree::Targets>,
}

impl KeptAcross {
    /// Bring it in line with `view` as just drawn: how many nodes are not
    /// what a whole tree has, or not where they were painted.
    pub(crate) fn wrong_after(&mut self, view: &RootView) -> usize {
        let facts = tree::Facts {
            title: "kept",
            layout: &view.layout,
            retained: &|id| view.boundaries.group(id, &view.tree),
            focused: None,
            typed: None,
            selection: None,
        };
        self.published.update(&view.tree, &facts, &self.targets);
        let (mut whole, targets) = (Published::default(), Mutex::default());
        whole.update(&view.tree, &facts, &targets);
        let pressed = match (self.targets.lock(), targets.lock()) {
            (Ok(kept), Ok(whole)) => usize::from(*kept != *whole),
            _ => 1,
        };
        pressed + self.published.differences(&whole) + self.published.misplaced(&view.layout)
    }
}
