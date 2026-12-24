use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use sumi::{AppContext as _, TestAppContext};

use super::Wake;
use crate::caret::blink::Next;
use crate::events::EventSender;
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use crate::window::RootView;

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[sumi::test]
fn the_view_wakes_once_when_the_last_letter_says(cx: &mut TestAppContext) {
    let tree = parse_tree(r#"{"type":"view","props":{"id":"1"},"children":[]}"#).unwrap();
    let (tx, _rx) = mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let view = cx.new(|cx| RootView::new(Document::new(tree), false, events, layout, cx));
    let woken = Rc::new(Cell::new(0));
    let count = Rc::clone(&woken);
    let _observed = cx.update(|cx| cx.observe(&view, move |_, _| count.set(count.get() + 1)));
    let mut wake = Wake::default();
    let mut set = |cx: &mut TestAppContext, next| {
        view.update(cx, |_, cx| wake.set(next, cx));
        cx.run_until_parked();
        wake.is_set()
    };
    let advance = |cx: &mut TestAppContext, by| {
        cx.executor().advance_clock(ms(by));
        cx.run_until_parked();
        woken.get()
    };

    // Three letters, 200 ms apart: due 500 ms after the last.
    for _ in 0..3 {
        assert!(set(cx, Next::At(ms(500))));
        assert_eq!(advance(cx, 200), 0);
    }
    assert_eq!(advance(cx, 290), 0);
    assert_eq!(advance(cx, 20), 1);
    assert_eq!(advance(cx, 2000), 1);

    // An earlier phase than the one it sleeps for.
    set(cx, Next::At(ms(500)));
    set(cx, Next::FadeUntil(ms(100)));
    assert_eq!(advance(cx, 110), 2);
    assert_eq!(advance(cx, 2000), 2);

    set(cx, Next::At(ms(500)));
    assert!(!set(cx, Next::Rest));
    assert_eq!(advance(cx, 2000), 2);
}
