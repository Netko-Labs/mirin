//! What a field or `focusable` view with `onFocusChange` hears of the
//! keyboard (docs/metal.md, "Focus"): `{"type":"focus","nodeId","focused",
//! "visible"}` when it takes it or lets it go, and when, while it has it,
//! the ring comes or goes (`visible`: the keyboard moved it there last,
//! CSS `:focus-visible`). Only changes are sent, worked out as the window
//! renders, after whatever moved the keyboard.

use sumi::Window;

use crate::window::RootView;

/// Named by a host binary that sends `focus` events; its `protocol` line
/// says `"focusEvents": true` too, and one from before refuses a tree with
/// `onFocusChange`.
pub const FOCUS_EVENTS_MARKER: &str = "MIRIN_METAL_FOCUS_EVENTS";

/// The listening node with the keyboard and whether its ring shows, as the
/// driver was last told.
pub(crate) type Heard = Option<(String, bool)>;

/// The events that take the driver from `was` to `now`: the one that let
/// the keyboard go first, then the one that has it.
pub(crate) fn changes(was: &Heard, now: &Heard) -> Vec<(String, bool, bool)> {
    if was == now {
        return Vec::new();
    }
    let mut events = Vec::new();
    if let Some((old, _)) = was {
        if now.as_ref().is_none_or(|(id, _)| id != old) {
            events.push((old.clone(), false, false));
        }
    }
    if let Some((id, visible)) = now {
        events.push((id.clone(), true, *visible));
    }
    events
}

impl RootView {
    /// Tell the listening node that took or let go of the keyboard, or
    /// whose ring came or went (`onFocusChange`).
    pub(crate) fn report_focus(&mut self, window: &Window) {
        let now = self.focused_stop(window).and_then(|id| {
            let stop = self.focus.order.stop(&id)?;
            stop.reports.then_some((id, self.focus.visible))
        });
        for (id, focused, visible) in changes(&self.focus.heard, &now) {
            self.events.focus(&id, focused, visible);
        }
        self.focus.heard = now;
    }
}

#[cfg(test)]
mod tests {
    use super::changes;

    fn heard(id: &str, visible: bool) -> super::Heard {
        Some((id.to_owned(), visible))
    }

    #[test]
    fn only_changes_are_told_the_one_that_lost_it_first() {
        assert!(changes(&None, &None).is_empty());
        assert_eq!(
            changes(&None, &heard("a", true)),
            [("a".into(), true, true)]
        );
        assert!(changes(&heard("a", true), &heard("a", true)).is_empty());
        // A press in the field it has: the ring goes, the keyboard stays.
        assert_eq!(
            changes(&heard("a", true), &heard("a", false)),
            [("a".into(), true, false)]
        );
        assert_eq!(
            changes(&heard("a", false), &heard("b", true)),
            [("a".into(), false, false), ("b".into(), true, true)]
        );
        assert_eq!(
            changes(&heard("b", true), &None),
            [("b".into(), false, false)]
        );
    }
}
