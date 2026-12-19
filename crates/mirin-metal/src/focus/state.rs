//! Focus handles, keyboard ownership and transitions for one window.

use std::collections::HashMap;

use sumi::{App, FocusHandle, Window};

use super::{order::Order, report, ring};
use crate::tree::NodeSpec;
use crate::window::RootView;

/// Named by a host binary that has the focus model, press modifiers, and the
/// visibility event: a driver checks for it before it sends `focusable`,
/// `focusGroup`, `focusTrap`, `focusRingColor`, or `onWindowKey` (an older
/// host refuses a tree with them).
pub const FOCUS_MARKER: &str = "MIRIN_METAL_FOCUS";

/// Renderer-owned focus state.
pub(crate) struct FocusState {
    pub(crate) order: Order,
    /// Focus handles of `focusable` views, by id (fields keep theirs in `InputState`).
    handles: HashMap<String, FocusHandle>,
    /// The window itself: it has the keyboard when no control does.
    pub(crate) root: FocusHandle,
    /// The keyboard moved focus last, so the ring shows (`:focus-visible`).
    pub(crate) visible: bool,
    /// The member of each group that last had the keyboard, where Tab enters it again.
    last: HashMap<String, String>,
    /// An `onWindowKey` view or a trap appeared: the keyboard goes back to the window.
    wants_root: bool,
    /// A menu or sheet temporarily owns the keyboard. Keep the selection
    /// visible in the field behind it until the trap stops covering it.
    covered: Option<String>,
    /// What the driver was last told: a field has the keyboard (`typing`).
    typing: Reported,
    /// What the listening node with the keyboard was last told (`report.rs`).
    pub(super) heard: report::Heard,
}

impl FocusState {
    pub(crate) fn covered(&self, id: &str) -> bool {
        self.covered.as_deref() == Some(id)
    }

    /// The focus handle of the `focusable` view `id`.
    pub(crate) fn handle(&self, id: &str) -> Option<&FocusHandle> {
        self.handles.get(id)
    }
}

/// A yes-or-no the driver hears only when it changes; it starts at no.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Reported(bool);

impl Reported {
    /// `now`, when the driver hasn't heard it yet.
    fn change(&mut self, now: bool) -> Option<bool> {
        (self.0 != now).then(|| {
            self.0 = now;
            now
        })
    }
}

impl FocusState {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            order: Order::default(),
            handles: HashMap::new(),
            root: cx.focus_handle(),
            visible: false,
            last: HashMap::new(),
            wants_root: false,
            covered: None,
            typing: Reported::default(),
            heard: None,
        }
    }

    /// Follow a new tree: handles for new focusable views, none for gone ones.
    pub(crate) fn sync(&mut self, tree: &NodeSpec, cx: &mut App) {
        let order = Order::of(tree);
        let appeared = |old: &[String], new: &[String]| new.iter().any(|id| !old.contains(id));
        if appeared(&self.order.window_keys, &order.window_keys)
            || appeared(&self.order.traps, &order.traps)
        {
            self.wants_root = true;
        }
        for stop in order.stops.iter().filter(|stop| !stop.field) {
            self.handles
                .entry(stop.id.clone())
                .or_insert_with(|| cx.focus_handle());
        }
        self.handles
            .retain(|id, _| order.stop(id).is_some_and(|stop| !stop.field));
        // A field removed and later replaced under the same id is a new
        // target. Forget it even if the driver sends both trees in one turn.
        if let Some(id) = &self.covered {
            if !order.stop(id).is_some_and(|stop| stop.field) {
                self.covered = None;
            }
        }
        self.order = order;
    }

    /// The focusable view with the keyboard.
    pub(crate) fn focused_view(&self, window: &Window) -> Option<&str> {
        self.handles
            .iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map(|(id, _)| id.as_str())
    }

    /// The ring's color and gap when `id` is to show one now.
    pub(super) fn ring_on(&self, id: &str, window: &Window) -> Option<(u32, Option<u32>)> {
        let focused = self.handles.get(id)?.is_focused(window);
        if !ring::ring_shows(self.visible, focused, window.is_window_active()) {
            return None;
        }
        self.order.stop(id).map(|stop| (stop.ring, stop.gap))
    }
}

impl RootView {
    /// Give the keyboard to a field or a focusable view, from the keyboard (the ring shows).
    pub(crate) fn focus_stop(&mut self, id: &str, window: &mut Window, cx: &mut App) {
        self.give_keyboard(id, true, window, cx);
    }

    /// Give the keyboard to a field or a focusable view; `visible`: the
    /// keyboard moved it there, so the ring shows (`:focus-visible`).
    pub(crate) fn give_keyboard(
        &mut self,
        id: &str,
        visible: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let handle = match self.inputs.get(id) {
            Some(state) => state.focus.clone(),
            None => match self.focus.handles.get(id) {
                Some(handle) => handle.clone(),
                None => return,
            },
        };
        if let Some(group) = self
            .focus
            .order
            .stop(id)
            .and_then(|stop| stop.group.clone())
        {
            self.focus.last.insert(group, id.to_owned());
        }
        // The ring changes with `visible` even when the keyboard stays.
        if std::mem::replace(&mut self.focus.visible, visible) != visible {
            window.refresh();
        }
        window.focus(&handle, cx);
    }

    /// The field or focusable view with the keyboard.
    pub(crate) fn focused_stop(&self, window: &Window) -> Option<String> {
        self.inputs
            .iter()
            .find(|(_, state)| state.focus.is_focused(window))
            .map(|(id, _)| id.as_str())
            .or_else(|| self.focus.focused_view(window))
            .map(str::to_owned)
    }

    /// Tab (or Shift+Tab, `back`) from `from`, a field or a view; none: the window.
    pub(crate) fn tab_from(
        &mut self,
        from: Option<&str>,
        back: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(id) = self.focus.order.tab(from, back, &self.focus.last) {
            self.focus_stop(&id, window, cx);
        }
    }

    /// A pointer press: the ring goes, and a focused view or field gives the
    /// keyboard back to the window, as a press outside a web page's field
    /// blurs it: its focus border and caret go and it hears `focused: false`.
    /// A field pressed takes it again itself (bubbling, after this); a press
    /// in the focused field or inside a `keepsFocus` view (set in the
    /// capture phase, before this) leaves it where it is. A key-taking view
    /// (a terminal's grid) keeps it.
    pub(crate) fn pointer_pressed(&mut self, window: &mut Window, cx: &mut App) {
        self.focus.visible = false;
        let keeps = std::mem::take(&mut self.press_keeps_focus);
        if keeps {
            return;
        }
        let field = self
            .inputs
            .values()
            .any(|state| state.focus.is_focused(window));
        if field || self.focus.focused_view(window).is_some() || self.embed_focused(window) {
            window.focus(&self.focus.root, cx);
        }
    }

    // An embed takes focus on a press and can pass shortcuts to the root.
    // Keep it separate from text_focused, which consumes those shortcuts.
    fn embed_focused(&self, window: &Window) -> bool {
        self.focus.order.trap().is_none() && self.embeds.holds_focus(window, &self.tree)
    }

    /// A field or a key-taking view has the keyboard: its keys are its own.
    pub(super) fn text_focused(&self, window: &Window) -> bool {
        self.inputs
            .values()
            .any(|state| state.focus.is_focused(window))
            || self
                .key_targets
                .values()
                .any(|target| target.focus.is_focused(window))
    }

    /// Tell the driver when a text field takes the keyboard or the last one
    /// lets it go (`typing`), so its menus' text keys can go to the field.
    /// A key-taking view (a terminal's grid) is not typing: its keys are raw.
    pub(crate) fn report_typing(&mut self, window: &Window) {
        let now = self
            .inputs
            .values()
            .any(|state| state.focus.is_focused(window));
        if let Some(typing) = self.focus.typing.change(now) {
            self.events.typing(typing);
        }
    }

    /// Before a new tree's autofocus: an `onWindowKey` view or a trap
    /// appeared, so the keyboard goes back to the window (a field that asks
    /// for it takes it after).
    pub(crate) fn focus_window_if_asked(&mut self, window: &mut Window, cx: &mut App) {
        if std::mem::take(&mut self.focus.wants_root) {
            if self.focus.order.trap().is_some() {
                if let Some((id, _)) = self.inputs.iter().find(|(id, state)| {
                    state.focus.is_focused(window) && !self.focus.order.reachable(id)
                }) {
                    self.focus.covered = Some(id.clone());
                }
            }
            window.focus(&self.focus.root, cx);
        }
    }

    /// After a new tree's autofocus: what had the keyboard went away, or is
    /// behind the trap now, so the window takes it. An embed still in the
    /// tree keeps it, however the tree changed around it (a page renaming
    /// itself redraws its tab as it is typed into); one gone is no longer
    /// in `embeds`, and none keeps it while a trap shows.
    pub(crate) fn settle_focus(&mut self, window: &mut Window, cx: &mut App) {
        let lost = match self.focus.focused_view(window) {
            Some(id) => !self.focus.order.reachable(id),
            None => !self.text_focused(window) && !self.embed_focused(window),
        };
        if lost {
            window.focus(&self.focus.root, cx);
        }
        // Replacing a menu with a sheet can leave the field behind a
        // different trap. Only restore after autofocus has had its turn.
        if let Some(id) = self.focus.covered.take() {
            if !self.focus.order.reachable(&id) {
                self.focus.covered = Some(id);
            } else if self.focus.root.is_focused(window) {
                self.give_keyboard(&id, self.focus.visible, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod state_tests {
    use super::super::ring::ring_shows;
    use super::Reported;

    #[test]
    fn typing_is_reported_only_when_it_changes() {
        let mut typing = Reported::default();
        // A window opens with no field typing: nothing to say.
        assert_eq!(typing.change(false), None);
        assert_eq!(typing.change(true), Some(true));
        // Another field taking the keyboard is still typing.
        assert_eq!(typing.change(true), None);
        assert_eq!(typing.change(false), Some(false));
        assert_eq!(typing.change(false), None);
    }

    #[test]
    fn the_ring_shows_only_in_the_active_window_after_the_keyboard_moved_focus() {
        assert!(ring_shows(true, true, true));
        // Another window came in front: the ring goes, and comes back with this one.
        assert!(!ring_shows(true, true, false));
        // A click hid it (`visible` false), or the view lost the keyboard.
        assert!(!ring_shows(false, true, true));
        assert!(!ring_shows(true, false, true));
    }
}
