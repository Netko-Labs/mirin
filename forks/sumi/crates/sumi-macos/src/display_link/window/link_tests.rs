//! mirin: the scheduler with a link attached. An hour-long refresh keeps
//! the real clock inside one period, so no test depends on its own speed.
use super::*;
use std::rc::Rc;

const REFRESH: Duration = Duration::from_secs(3600);

#[derive(Clone)]
struct FakeLink(Rc<Cell<bool>>);

impl PauseSwitch for FakeLink {
    fn is_paused(&self) -> bool {
        self.0.get()
    }

    fn set_paused(&self, value: bool) {
        self.0.set(value);
    }
}

fn attach(paused: bool, presentation: Option<Presentation>) -> (WindowFrames, FakeLink) {
    let link = FakeLink(Rc::new(Cell::new(paused)));
    let frames = WindowFrames::default();
    frames.replace(Some(WindowLink {
        switch: Box::new(link.clone()),
        presentation,
    }));
    (frames, link)
}

fn fast(paused: bool) -> (WindowFrames, FakeLink) {
    attach(paused, Some(Presentation::new(REFRESH)))
}

fn submit(frames: &WindowFrames, draws: usize) {
    for _ in 0..draws {
        let _ = frames.track_draw();
    }
}

fn turn(frames: &WindowFrames, draw: impl FnOnce()) -> bool {
    let ran = Cell::new(false);
    frames.turn(
        || Some(()),
        |()| {
            ran.set(true);
            draw();
        },
    );
    ran.get()
}

#[test]
fn an_isolated_redraw_runs_locally_and_leaves_the_link_paused() {
    let (frames, link) = fast(true);
    assert!(frames.wake(true));
    assert!(frames.local_frame_pending());
    assert!(turn(&frames, || frames.presented()));
    assert!(!frames.local_frame_pending());
    assert!(link.is_paused());
}

#[test]
fn a_redraw_ahead_of_its_slot_wakes_the_link_instead_of_drawing() {
    let (frames, link) = fast(true);
    submit(&frames, 2);
    assert!(!frames.wake(true));
    assert!(!frames.local_frame_pending());
    assert!(!link.is_paused());
}

#[test]
fn a_running_link_keeps_a_first_redraw_for_its_own_tick() {
    let (frames, link) = fast(false);
    assert!(!frames.wake(true));
    assert!(!frames.local_frame_pending());
    assert!(!link.is_paused());
}

#[test]
fn an_animation_request_wakes_a_paused_link() {
    for presentation in [None, Some(Presentation::new(REFRESH))] {
        let (frames, link) = attach(true, presentation);
        assert!(!frames.wake(false));
        assert!(!frames.local_frame_pending());
        assert!(!link.is_paused());
    }
}

#[test]
fn a_second_wake_cannot_queue_a_second_local_turn() {
    let (frames, _) = fast(true);
    assert!(frames.wake(true));
    assert!(!frames.wake(true));
    assert!(turn(&frames, || {
        assert!(!frames.wake(true), "a draw never queues itself again");
        frames.presented();
    }));
}

#[test]
fn a_slow_screen_draws_locally_only_from_a_paused_link() {
    let (frames, link) = attach(true, None);
    assert!(frames.wake(true));
    assert!(!link.is_paused());
    assert!(turn(&frames, || frames.presented()));
    assert!(!frames.wake(true));
}

#[test]
fn a_backlogged_turn_keeps_its_callback_and_wakes_the_link() {
    let (frames, link) = fast(true);
    frames.wake(true);
    submit(&frames, 11);
    assert!(!frames.defer_redraw(), "one late sample is not a backlog");
    submit(&frames, 8);

    let took = Cell::new(false);
    frames.turn(
        || {
            took.set(true);
            Some(())
        },
        |()| panic!("a backlogged window must not draw"),
    );
    assert!(!took.get());
    assert!(!link.is_paused());
    assert!(!frames.local_frame_pending());
    assert_eq!(frames.demand.get(), Demand::Redraw);
}

#[test]
fn a_turn_ends_with_the_link_running_only_for_work_left_over() {
    let (frames, link) = fast(false);
    assert!(turn(&frames, || frames.presented()));
    assert!(link.is_paused());
    assert!(turn(&frames, || {
        frames.presented();
        frames.wake(false);
    }));
    assert!(!link.is_paused());
    assert!(turn(&frames, || {}));
    assert!(link.is_paused());
}

#[test]
fn a_turn_without_a_callback_loses_no_request() {
    let (frames, _) = fast(true);
    frames.wake(true);
    frames.turn(|| None::<()>, |()| panic!("there is nothing to run"));
    assert_eq!(frames.demand.get(), Demand::Redraw);
    assert!(!frames.in_callback.get());
}
