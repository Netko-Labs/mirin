//! Host-wide, edge-triggered notifications. No timer or display polling.

use super::wire::MAX_ID;
use crate::{DisplayChange, EventKind, NativeUiEvent};
use std::sync::mpsc::Sender;
use sumi::{App, DisplayEvent, Subscription};

fn change(event: DisplayEvent) -> Option<EventKind> {
    let (id, kind) = match event {
        DisplayEvent::Added(id) => (id, DisplayChange::Added),
        DisplayEvent::Removed(id) => (id, DisplayChange::Removed),
        DisplayEvent::Changed { id, .. } => (id, DisplayChange::Changed),
        _ => return None,
    };
    let id = u64::from(id);
    (id <= MAX_ID).then_some(EventKind::DisplayChange { id, kind })
}

pub(crate) fn observe(cx: &App, events: Sender<NativeUiEvent>) -> [Subscription; 3] {
    let send = move |kind| {
        let _ = events.send(NativeUiEvent {
            node_id: "root".into(),
            kind,
            bounds: None,
        });
    };
    let sleep = send.clone();
    let wake = send.clone();
    [
        cx.observe_displays(move |event, _| {
            if let Some(kind) = change(event) {
                send(kind);
            }
        }),
        cx.on_system_sleep(move |_| sleep(EventKind::SystemSleep)),
        cx.on_system_wake(move |_| wake(EventKind::SystemWake)),
    ]
}

#[test]
fn display_ids_are_preserved_for_refresh_and_detach() {
    use sumi::{DisplayChanges, DisplayId};
    let id = DisplayId::new(0);
    for (event, kind) in [
        (DisplayEvent::Added(id), DisplayChange::Added),
        (
            DisplayEvent::Changed {
                id,
                changes: DisplayChanges::BOUNDS,
            },
            DisplayChange::Changed,
        ),
        (DisplayEvent::Removed(id), DisplayChange::Removed),
    ] {
        assert_eq!(
            change(event),
            Some(EventKind::DisplayChange { id: 0, kind })
        );
    }
    assert_eq!(
        change(DisplayEvent::Added(DisplayId::new(MAX_ID + 1))),
        None
    );
}

#[sumi::test]
fn observers_follow_the_host_lifetime(cx: &mut sumi::TestAppContext) {
    use std::time::Duration;
    let (tx, rx) = std::sync::mpsc::channel();
    let subscription = cx.update(|app| observe(app, tx));
    let id = sumi::DisplayId::new(7);
    cx.simulate_display_added(id, None);
    cx.simulate_display_refresh_interval_change(id, Some(Duration::from_millis(10)));
    cx.simulate_display_removed(id);
    for kind in [
        DisplayChange::Added,
        DisplayChange::Changed,
        DisplayChange::Removed,
    ] {
        let event = rx.try_recv().unwrap();
        assert_eq!(event.kind, EventKind::DisplayChange { id: 7, kind });
    }
    drop(subscription);
    cx.simulate_display_added(id, None);
    assert!(rx.try_recv().is_err());
}
