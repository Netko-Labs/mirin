//! Focus moved by the driver (docs/metal.md, "Focus"): `{"focus":{"id",
//! "visible"}}` gives a field, a `focusable` view or an embed the keyboard,
//! and `{"blur":{"id"}}` gives it back to the window from the one that has
//! it (`ViewHandle.focus()`, `EmbedHandle.focus()` and `blur()` in
//! `@mirinjs/metal`). Applied after the trees sent before them, as the
//! scroll lines are.

use sumi::{App, Window};

use crate::window::RootView;

/// Named by a host binary that takes the `focus` and `blur` lines; its
/// `protocol` line says `"focusCommands": true` too.
pub const FOCUS_COMMANDS_MARKER: &str = "MIRIN_METAL_FOCUS_COMMANDS";

/// What the driver asks of the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusCommand {
    /// Give field, `focusable` view or embed `id` the keyboard. `visible`:
    /// whether its ring shows, as if the keyboard had moved it there
    /// (`Some(true)`) or a press had (`Some(false)`); none keeps what moved
    /// focus last. An embed draws no ring: it is told it has the keyboard,
    /// as a press on it tells it.
    Focus { id: String, visible: Option<bool> },
    /// Give the keyboard back to the window, when `id` has it.
    Blur { id: String },
}

impl RootView {
    /// Do what the driver asked. A node that is not a field, a `focusable`
    /// view or an embed, or that is behind the shown trap, is left alone
    /// (the trap would take the keyboard back at once; an embed is never in
    /// one, so none takes it while a trap shows); a blur of a node that
    /// hasn't the keyboard does nothing.
    pub(crate) fn focus_command(
        &mut self,
        command: FocusCommand,
        window: &mut Window,
        cx: &mut App,
    ) {
        match command {
            FocusCommand::Focus { id, visible } => {
                if !self.focus.order.reachable(&id) {
                    if self.focus.order.trap().is_none() && self.embeds.focus(&id, window, cx) {
                        return;
                    }
                    eprintln!(
                        "[mirin-metal] focus: no field, focusable view or embed {id:?} the keyboard can reach"
                    );
                    return;
                }
                let visible = visible.unwrap_or(self.focus.visible);
                // An embed with the keyboard is told it lost it, as a press
                // elsewhere tells it, or its producer keeps modifiers held.
                self.embeds.lose_keyboard();
                self.give_keyboard(&id, visible, window, cx);
            }
            FocusCommand::Blur { id } => {
                if self.embeds.blur(&id, window)
                    || self.focused_stop(window).as_deref() == Some(id.as_str())
                {
                    window.focus(&self.focus.root, cx);
                }
            }
        }
    }
}
