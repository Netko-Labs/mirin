//! One frame for an action and the driver's answer to it.
//!
//! A letter changes the host's field at once and, about a millisecond later,
//! whatever the driver patches for it. A frame for each costs twice, so the
//! first waits for the answer when the driver's last one came quickly. A
//! driver that is slow, or has nothing to answer, is waited for once
//! (`LONGEST_WAIT`) and not again until it answers in time.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use sumi::FrameWait;

use crate::events::EventKind;

/// Short beside a refresh (8 ms at 120 Hz), long beside a quick answer.
const LONGEST_WAIT: Duration = Duration::from_millis(3);

#[derive(Clone, Default)]
pub(crate) struct Answers(Rc<State>);

#[derive(Default)]
struct State {
    /// Set where the platform's frames can wait.
    frame: OnceCell<FrameWait>,
    /// When the driver was told of what it has not answered yet.
    asked_at: Cell<Option<Instant>>,
    is_quick: Cell<bool>,
}

impl Answers {
    pub(crate) fn hold_back(&self, frame: FrameWait) {
        let _ = self.0.frame.set(frame);
    }

    /// The driver is told of `kind` now.
    pub(crate) fn ask(&self, kind: &EventKind) {
        if is_answered(kind) {
            self.ask_at(Instant::now());
        }
    }

    /// What the driver sent is about to be shown.
    pub(crate) fn come(&self) {
        self.come_at(Instant::now());
    }

    fn ask_at(&self, now: Instant) {
        let state = &self.0;
        let Some(frame) = state.frame.get() else {
            return;
        };
        if let Some(asked_at) = state.asked_at.get() {
            // One action is several events: they wait for one answer.
            if now - asked_at < LONGEST_WAIT {
                return;
            }
            state.is_quick.set(false);
        }
        state.asked_at.set(Some(now));
        if state.is_quick.get() {
            frame.wait_until(now + LONGEST_WAIT);
        }
    }

    fn come_at(&self, now: Instant) {
        let state = &self.0;
        let (Some(frame), Some(asked_at)) = (state.frame.get(), state.asked_at.take()) else {
            return;
        };
        state.is_quick.set(now - asked_at < LONGEST_WAIT);
        frame.end();
    }
}

/// Whether a driver mostly changes its tree for it. A scroll or a drag is
/// followed by the host itself and must not wait.
fn is_answered(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Press(_)
            | EventKind::RunPress { .. }
            | EventKind::Hover { .. }
            | EventKind::Change { .. }
            | EventKind::Submit { .. }
            | EventKind::Key { .. }
            | EventKind::KeyDown(_)
            | EventKind::WindowKey { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUICK: Duration = Duration::from_millis(1);
    const SLOW: Duration = Duration::from_millis(20);
    const PAUSE: Duration = Duration::from_secs(1);

    fn answers() -> (Answers, FrameWait) {
        let (answers, frame) = (Answers::default(), FrameWait::default());
        answers.hold_back(frame.clone());
        (answers, frame)
    }

    #[test]
    fn a_frame_waits_for_a_driver_that_answered_quickly() {
        let (answers, frame) = answers();
        let first = Instant::now() + PAUSE;
        answers.ask_at(first);
        assert_eq!(frame.deadline(), None, "nothing is known of the driver");
        answers.come_at(first + QUICK);

        let second = first + PAUSE;
        answers.ask_at(second);
        assert_eq!(frame.deadline(), Some(second + LONGEST_WAIT));
        // The same letter's next event doesn't make it longer.
        answers.ask_at(second + QUICK);
        assert_eq!(frame.deadline(), Some(second + LONGEST_WAIT));
        answers.come_at(second + QUICK);
        assert_eq!(frame.deadline(), None);
    }

    #[test]
    fn a_driver_that_does_not_answer_in_time_is_not_waited_for() {
        for late in [None, Some(SLOW)] {
            let (answers, frame) = answers();
            let mut now = Instant::now() + PAUSE;
            answers.ask_at(now);
            answers.come_at(now + QUICK);
            now += PAUSE;
            answers.ask_at(now);
            if let Some(late) = late {
                answers.come_at(now + late);
            }
            frame.end();
            now += PAUSE;
            answers.ask_at(now);
            assert_eq!(frame.deadline(), None);

            answers.come_at(now + QUICK);
            now += PAUSE;
            answers.ask_at(now);
            assert!(frame.deadline().is_some(), "it answers quickly again");
        }
    }

    #[test]
    fn only_what_is_answered_is_waited_for() {
        assert!(is_answered(&EventKind::Hover { hovered: true }));
        assert!(!is_answered(&EventKind::Wheel { dx: 0.0, dy: 1.0 }));
        assert!(!is_answered(&EventKind::Typing { typing: true }));
    }
}
