//! Wakes the view for the caret's next phase (`Next::At`, `Next::FadeUntil`).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use sumi::{Context, Task};

use super::blink::Next;
use crate::window::RootView;

/// The view's timer. Each letter moves the next phase later, and a timer
/// made anew for each wakes threads twice, to set it and to drop the last
/// one. So one that wakes too early sleeps on instead.
#[derive(Default)]
pub(crate) struct Wake {
    due: Rc<Cell<Option<Instant>>>,
    /// When the timer looks at `due`, `None` while there is none.
    looks_at: Rc<Cell<Option<Instant>>>,
    timer: Option<Task<()>>,
}

impl Wake {
    /// Wake the view when `next` says, and not when an earlier one did.
    pub(crate) fn set(&mut self, next: Next, cx: &mut Context<RootView>) {
        let (Next::At(delay) | Next::FadeUntil(delay)) = next else {
            self.timer = None;
            self.looks_at.set(None);
            return;
        };
        let due = cx.background_executor().now() + delay;
        self.due.set(Some(due));
        if self.looks_at.get().is_some_and(|at| at <= due) {
            return;
        }
        self.looks_at.set(Some(due));
        let (due, looks_at) = (Rc::clone(&self.due), Rc::clone(&self.looks_at));
        // Drops (cancels) a later timer.
        self.timer = Some(cx.spawn(async move |this, cx| {
            while let Some(at) = due.get() {
                let now = cx.background_executor().now();
                if at <= now {
                    break;
                }
                looks_at.set(Some(at));
                cx.background_executor().timer(at - now).await;
            }
            looks_at.set(None);
            // The window may be gone by then: nothing to render.
            let _ = this.update(cx, |view, cx| {
                crate::retain::over::draw_live(view.caret_in, cx)
            });
        }));
    }

    #[cfg(test)]
    pub(crate) fn is_set(&self) -> bool {
        self.looks_at.get().is_some()
    }
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod tests;
