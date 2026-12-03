//! Keys that reach the window itself (docs/metal.md, "Focus"): Tab, the
//! arrows and Home and End in a `focusGroup`, Space and Enter on the
//! focused view, and the rest to the last `onWindowKey` view.

use sumi::{div, prelude::*, AnyElement, Context, KeyDownEvent, Window};

use crate::events::{KeyDown, Modifiers};

/// Named by a host binary whose Home and End move to a focus group's first
/// and last member; its `protocol` line says `"groupEnds": true` too.
pub const GROUP_ENDS_MARKER: &str = "MIRIN_METAL_GROUP_ENDS";
use crate::window::RootView;

/// The outermost element: it holds the window's own focus and hears every
/// key no field or key-taking view stopped.
pub(crate) fn key_root(
    content: AnyElement,
    view: &RootView,
    cx: &mut Context<RootView>,
) -> AnyElement {
    div()
        .id("mirin-focus")
        .size_full()
        .track_focus(&view.focus.root)
        .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
            view.window_key_down(event, window, cx);
        }))
        // A capture hears a modifier change as a move (`pointer.rs`).
        .on_modifiers_changed(cx.listener(
            |view, event: &sumi::ModifiersChangedEvent, window, _cx| {
                view.modifiers_changed(event, window);
            },
        ))
        .child(content)
        .into_any_element()
}

impl RootView {
    /// A key that reached the window: Tab, and the arrows and Home and End
    /// in a group, move focus, Space and Enter are the focused view's, and
    /// the rest go to `onWindowKey`.
    fn window_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A field's or a key-taking view's keys are its own, taken or not.
        if self.text_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let held = keystroke.modifiers;
        let plain = !held.control && !held.alt && !held.platform && !held.function;
        let focused = self.focus.focused_view(window).map(str::to_owned);
        let key = keystroke.key.as_str();
        match key {
            "tab" if plain => {
                self.tab_from(focused.as_deref(), held.shift, window, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "left" | "up" | "right" | "down" | "home" | "end" if plain && !held.shift => {
                if let Some(from) = focused.as_deref() {
                    if self.move_in_group(from, key, window, cx) {
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                }
            }
            // The focused view's: pressed once as the key goes down, not again while it repeats.
            "enter" | "space" if plain && !held.shift => {
                if let Some(id) = focused.as_deref() {
                    if !event.is_held {
                        self.events.press(id, Modifiers::default());
                    }
                    cx.stop_propagation();
                    return;
                }
            }
            _ => {}
        }
        let Some(target) = self.focus.order.window_key().map(str::to_owned) else {
            return;
        };
        let paste = held.control && !held.alt && !held.platform && key == "v";
        let pasted = paste
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        self.events.window_key(
            &target,
            KeyDown {
                key: keystroke.key.clone(),
                text: keystroke.key_char.clone(),
                ctrl: held.control,
                alt: held.alt,
                shift: held.shift,
                platform: held.platform,
                repeat: event.is_held,
            },
            pasted,
        );
        cx.stop_propagation();
    }

    /// An arrow, Home or End (`key`) on `from`, a member of a `focusGroup`:
    /// the keyboard goes to the member before or after it (stopping at the
    /// ends) or to the first or last, which is pressed in a group that
    /// `selectsOnFocus`. False when `from` is in no group: the key is not
    /// the focus model's.
    fn move_in_group(
        &mut self,
        from: &str,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(group) = self
            .focus
            .order
            .stop(from)
            .and_then(|stop| stop.group.clone())
        else {
            return false;
        };
        let to = match key {
            "home" => self.focus.order.group_end(from, false),
            "end" => self.focus.order.group_end(from, true),
            "left" | "up" => self.focus.order.arrow(from, -1),
            _ => self.focus.order.arrow(from, 1),
        };
        if let Some(to) = to {
            self.focus_stop(&to, window, cx);
            if self.focus.order.selects(&group) {
                self.events.press(&to, Modifiers::default());
            }
        }
        true
    }
}
