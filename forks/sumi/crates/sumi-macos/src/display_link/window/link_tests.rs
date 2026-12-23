//! mirin: the scheduler with a link attached. An hour-long refresh keeps
//! the clock inside one period unless a test advances it.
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
        Clock::advance(REFRESH);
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
    submit(&frames, 1);
    submit_now(&frames);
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
fn a_queued_frame_costs_one_update_and_keeps_its_callback() {
    let refresh = REFRESH / 1000;
    let (frames, link) = attach(false, Some(Presentation::new(refresh)));
    let draw = |wait| {
        if let Some(presented) = frames.track_draw() {
            presented(wait);
        }
        frames.presented();
    };
    for _ in 0..16 {
        assert!(update(&frames, || draw(refresh)));
        Clock::advance(refresh);
    }
    let mut late = 0;
    while update(&frames, || draw(refresh * 2)) {
        Clock::advance(refresh);
        late += 1;
        assert!(late < 32, "the queue was never noticed");
    }
    assert_eq!((link.is_paused(), frames.demand.get()), (false, Demand::Redraw));
    Clock::advance(refresh / 2);
    assert!(!turn(&frames, || {}), "a tick brings nothing newer");
    Clock::advance(refresh / 2);
    assert!(update(&frames, || draw(refresh)));
}

fn update(frames: &WindowFrames, draw: impl FnOnce()) -> bool {
    frames.wake(true);
    turn(frames, draw)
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

// Each update waits most of a refresh for its tick, as after a late one.
fn stale_draws(frames: &WindowFrames, draws: usize) {
    for _ in 0..draws {
        assert!(stale_draw(frames, REFRESH));
    }
}

fn stale_draw(frames: &WindowFrames, refresh: Duration) -> bool {
    Clock::advance(refresh / 4);
    frames.wake(true);
    Clock::advance(refresh * 3 / 4);
    turn(frames, || submit_now(frames))
}

fn submit_now(frames: &WindowFrames) {
    if let Some(presented) = frames.track_draw() {
        presented(REFRESH);
    }
    frames.presented();
}

#[test]
fn a_stale_stream_gives_up_one_tick_and_draws_its_next_update_on_arrival() {
    let (frames, link) = fast(false);
    submit(&frames, 1);
    assert!(turn(&frames, || submit_now(&frames)));
    stale_draws(&frames, 7);
    assert!(!stale_draw(&frames, REFRESH));
    assert!(!link.is_paused(), "the next tick must cover a last update");

    Clock::advance(REFRESH / 4);
    assert!(frames.wake(false), "the window is still dirty");
    assert!(frames.local_frame_pending());
    assert!(turn(&frames, || submit_now(&frames)));
    Clock::advance(REFRESH / 4);
    assert!(!frames.wake(true));
    Clock::advance(REFRESH / 2);
    assert!(!frames.wake(false), "only one update draws early");
}

#[test]
fn a_skipped_tick_without_another_update_draws_on_the_next_one() {
    let (frames, _) = fast(false);
    submit(&frames, 1);
    assert!(turn(&frames, || submit_now(&frames)));
    stale_draws(&frames, 7);
    assert!(!stale_draw(&frames, REFRESH));
    Clock::advance(REFRESH);
    assert!(turn(&frames, || submit_now(&frames)));
}

#[test]
fn a_draw_that_asks_for_another_is_never_stale() {
    let (frames, _) = fast(false);
    submit(&frames, 1);
    for _ in 0..40 {
        assert!(turn(&frames, || {
            submit_now(&frames);
            frames.wake(true);
        }));
        Clock::advance(REFRESH);
    }
}

#[test]
fn two_redraws_of_a_steady_stream_never_share_a_refresh() {
    let (frames, link) = fast(true);
    submit(&frames, 8);
    assert!(turn(&frames, || submit_now(&frames)));
    Clock::advance(REFRESH / 4);
    assert!(!frames.wake(true));
    assert!(!link.is_paused());
    assert!(!turn(&frames, || {}), "an early tick waits too");
    Clock::advance(REFRESH / 4);
    assert!(turn(&frames, || submit_now(&frames)));
}

#[test]
fn one_late_update_leaves_a_stream_steady() {
    let (frames, _) = fast(true);
    submit(&frames, 20);
    Clock::advance(REFRESH);
    submit_now(&frames);
    Clock::advance(REFRESH / 4);
    assert!(!frames.wake(true));
}

#[test]
fn a_stream_that_slows_down_stops_being_steady() {
    let (frames, _) = fast(true);
    submit(&frames, 40);
    Clock::advance(REFRESH);
    submit(&frames, 1);
    Clock::advance(REFRESH);
    submit_now(&frames);
    Clock::advance(REFRESH / 4);
    assert!(frames.wake(true));
}

#[test]
fn an_echo_draws_right_after_its_key() {
    let (frames, _) = fast(true);
    submit(&frames, 20);
    for idle in [8, 2, 2, 2] {
        Clock::advance(REFRESH * idle);
        for _ in 0..2 {
            assert!(frames.wake(true));
            assert!(turn(&frames, || submit_now(&frames)));
            Clock::advance(REFRESH / 4);
        }
    }
}

#[test]
fn a_fresh_draw_restarts_the_count_of_stale_ones() {
    let (frames, _) = fast(false);
    submit(&frames, 1);
    assert!(turn(&frames, || submit_now(&frames)));
    stale_draws(&frames, 7);
    Clock::advance(REFRESH * 3 / 4);
    frames.wake(true);
    Clock::advance(REFRESH / 4);
    assert!(turn(&frames, || submit_now(&frames)));
    stale_draws(&frames, 7);
    assert!(!stale_draw(&frames, REFRESH));
}

#[test]
fn a_stream_that_stays_stale_loses_one_tick_a_second() {
    let refresh = Duration::from_secs(1) / 120;
    let (frames, _) = attach(false, Some(Presentation::new(refresh)));
    let skipped = (0..360).filter(|_| !stale_draw(&frames, refresh)).count();
    assert_eq!(skipped, 3);
}
