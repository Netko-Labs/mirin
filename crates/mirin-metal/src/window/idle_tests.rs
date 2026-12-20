//! A static window should schedule work after a draw only where the host
//! can give the allocator's free pages back to the system.
use super::RootView;
use crate::events::EventSender;
use crate::patch::Document;
use crate::sim::LayoutMap;
use crate::tree::parse_tree;
use std::sync::mpsc;
use sumi::TestAppContext;

#[sumi::test]
fn only_glibc_windows_schedule_an_idle_trim(cx: &mut TestAppContext) {
    let scheduler = cx.dispatcher.scheduler().clone();
    let tree = parse_tree(r#"{"type":"view","props":{"id":"1"},"children":[]}"#).unwrap();
    let (tx, _rx) = mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx, layout.clone());
    let (_view, window) =
        cx.add_window_view(|_, cx| RootView::new(Document::new(tree), false, events, layout, cx));

    let check = |window: &mut sumi::VisualTestContext| {
        window.run_until_parked();
        assert_eq!(
            scheduler.advance_clock_to_next_timer(),
            cfg!(all(target_os = "linux", target_env = "gnu"))
        );
        window.run_until_parked();
        assert!(!scheduler.has_pending_tasks());
    };

    check(window);
    window.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    check(window);
}
