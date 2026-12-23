//! The tree over AT-SPI, through AccessKit's Unix adapter: it joins the
//! accessibility bus when the session has accessibility on
//! (`org.a11y.Status.IsEnabled`), asks for the tree then, and turns each
//! update into the events Orca listens for (focus, the active descendant,
//! names, states). Its handlers run on its own thread.
//!
//! The tree lives on the window's thread, so the adapter is never handed
//! one from its own: asked for the first tree, it is told there is none
//! yet and the window is woken to publish it (`wake`). Until it asks, and
//! after accessibility is turned off again, nobody listens and the window
//! builds nothing; until something reads it, next to nothing (`stub.rs`).
//!
//! A shown window that has the keyboard announces itself (`window:activate`,
//! then the focused node: the vendored adapter, forks/accesskit_unix), and
//! one that goes (closed, or hidden by a resident host) deactivates first.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, TreeUpdate,
};
use accesskit_unix::Adapter;

/// What the adapter's thread tells the window's. Both are set while the
/// adapter's state is locked, as is the update the window answers with, so
/// an adapter waiting for its first tree always gets a whole one.
#[derive(Default)]
struct Listening {
    /// The adapter is on the accessibility bus.
    active: AtomicBool,
    /// It has no tree: the next update is the whole tree.
    whole: AtomicBool,
}

struct Activation<W> {
    listening: Arc<Listening>,
    wake: W,
}

impl<W: Fn() + Send> ActivationHandler for Activation<W> {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.listening.whole.store(true, Ordering::Release);
        self.listening.active.store(true, Ordering::Release);
        (self.wake)();
        None
    }
}

struct Actions<F>(F);

/// The actions a screen reader's request is passed on for: a press (and
/// a disclosure's expand or collapse, which press it), moving the keyboard,
/// a field's text or selection, a value set or stepped; the targets decide
/// what each one does to which node (`tree::Targets::request`).
const HANDLED: [Action; 9] = [
    Action::Click,
    Action::Expand,
    Action::Collapse,
    Action::Focus,
    Action::SetValue,
    Action::ReplaceSelectedText,
    Action::SetTextSelection,
    Action::Increment,
    Action::Decrement,
];

impl<F: Fn(ActionRequest) + Send> ActionHandler for Actions<F> {
    fn do_action(&mut self, request: ActionRequest) {
        if HANDLED.contains(&request.action) {
            (self.0)(request);
        }
    }
}

struct Deactivation(Arc<Listening>);

impl DeactivationHandler for Deactivation {
    fn deactivate_accessibility(&mut self) {
        self.0.active.store(false, Ordering::Release);
    }
}

/// Name the application on the accessibility bus; only the first name, given
/// before the first tree is published, counts.
pub(crate) fn name_app(name: &str) {
    accesskit_unix::set_app_name(name);
}

/// `MIRIN_METAL_ACCESSIBLE=all`: whole trees from the start, as if something
/// read them (`access/stub.rs`).
fn wants_all() -> bool {
    std::env::var(super::ACCESSIBLE_MARKER).is_ok_and(|value| value == "all")
}

pub(crate) struct Publisher {
    adapter: Adapter,
    listening: Arc<Listening>,
}

impl Drop for Publisher {
    /// The window goes: Orca hears it deactivate, so the next window shown
    /// (the same surface opened again) is a new activation, not a stale one.
    fn drop(&mut self) {
        self.adapter.update_window_focus_state(false);
    }
}

impl Publisher {
    /// `act` gets what a screen reader asked (a click or a focus) and its
    /// node; `wake` is called when the adapter wants the tree. Both run on
    /// the adapter's thread.
    pub(crate) fn new(
        act: impl Fn(ActionRequest) + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        if !wants_all() {
            accesskit_unix::wait_for_readers();
        }
        let listening: Arc<Listening> = Arc::default();
        let adapter = Adapter::new(
            Activation {
                listening: Arc::clone(&listening),
                wake,
            },
            Actions(act),
            Deactivation(Arc::clone(&listening)),
        );
        Self { adapter, listening }
    }

    /// Whether the adapter is on the accessibility bus: while it is not,
    /// a tree would go nowhere.
    pub(crate) fn listening(&self) -> bool {
        self.listening.active.load(Ordering::Acquire)
    }

    /// Whether the adapter waits for its first tree.
    pub(crate) fn wants_whole(&self) -> bool {
        self.listening.whole.load(Ordering::Acquire)
    }

    /// Whether nothing has read the application: a stub of the tree will do.
    pub(crate) fn unread(&self) -> bool {
        accesskit_unix::unread()
    }

    /// The last update was the whole tree, for something that waits to read it.
    pub(crate) fn whole_tree_given(&self) {
        self.adapter.whole_tree_given();
    }

    /// How many AT-SPI signals the process has made for the accessibility
    /// bus so far: the difference across an update is what it tells the bus.
    pub(crate) fn signals(&self) -> u64 {
        accesskit_unix::signals_queued()
    }

    /// Whether the window has the keyboard, for an adapter that is given no
    /// tree (it announces the window when a screen reader starts).
    pub(crate) fn window_active(&mut self, active: bool) {
        self.adapter.update_window_focus_state(active);
    }

    /// Hand the adapter what `build` makes, if it is listening: the whole
    /// tree when `build` is told so (the adapter has none), else what
    /// changed. Then whether the window has the keyboard.
    pub(crate) fn publish(&mut self, active: bool, build: impl FnOnce(bool) -> TreeUpdate) {
        let listening = &self.listening;
        self.adapter
            .update_if_active(|| build(listening.whole.swap(false, Ordering::AcqRel)));
        self.adapter.update_window_focus_state(active);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use accesskit::{Action, ActionHandler, ActionRequest, NodeId, TreeId};

    use super::Actions;

    #[test]
    fn every_action_a_node_takes_is_passed_on() {
        let passed = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&passed);
        let mut actions = Actions(move |request: ActionRequest| {
            seen.lock().unwrap().push(request.action);
        });
        let asked = [
            Action::Click,
            Action::Expand,
            Action::Collapse,
            Action::Focus,
            Action::Increment,
            Action::Decrement,
            Action::SetValue,
            Action::ScrollIntoView,
        ];
        for action in asked {
            actions.do_action(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: NodeId(1),
                data: None,
            });
        }
        // What no node takes (a scroll into view) is left alone.
        assert_eq!(*passed.lock().unwrap(), &asked[..7]);
    }
}
