use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// Lets a window's next frame wait a moment for something that is about to
/// change it again, so one frame shows both.
///
/// Only a frame the window asked for itself waits. One the compositor paces
/// is drawn when it is due.
#[derive(Clone, Default)]
pub struct FrameWait(Rc<Cell<Option<Instant>>>);

impl FrameWait {
    /// Draw no frame before `deadline`, or before [`Self::end`].
    pub fn wait_until(&self, deadline: Instant) {
        self.0.set(Some(deadline));
    }

    /// Stop waiting. A frame that waited is drawn once the window asks for
    /// one again, so end the wait before the change is made.
    pub fn end(&self) {
        self.0.set(None);
    }

    /// For a platform with a frame to draw: how long it waits, if it does.
    pub fn deadline(&self) -> Option<Instant> {
        self.0.get().filter(|deadline| *deadline > Instant::now())
    }
}
