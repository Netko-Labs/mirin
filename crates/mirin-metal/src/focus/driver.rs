//! Focus moved by the driver (docs/metal.md, "Focus"): `{"focus":{"id",
//! "visible"}}` gives a field, a `focusable` view or an embed the keyboard,
//! and `{"blur":{"id"}}` gives it back to the window from the one that has
//! it (`ViewHandle.focus()`, `EmbedHandle.focus()` and `blur()` in
//! `@mirinjs/metal`), and `{"edit":{"id","command"}}` cuts, copies, pastes
//! or selects all in a field as its keys do (`TextInputHandle.edit()`: a
//! field's editing menu). Applied after the trees sent before them, as the
//! scroll lines are.

use sumi::{App, Keystroke, Modifiers, Window};

use crate::window::RootView;

/// Named by a host binary that takes the `focus` and `blur` lines; its
/// `protocol` line says `"focusCommands": true` too.
pub const FOCUS_COMMANDS_MARKER: &str = "MIRIN_METAL_FOCUS_COMMANDS";

/// What a field's editing menu asks of it (`{"edit":{"id","command"}}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldEdit {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl FieldEdit {
    /// The key that does it in a field: the same code runs, so a secure
    /// field still never copies or cuts, and the driver hears what changed.
    fn keystroke(self) -> Keystroke {
        let key = match self {
            FieldEdit::Cut => "x",
            FieldEdit::Copy => "c",
            FieldEdit::Paste => "v",
            FieldEdit::SelectAll => "a",
        };
        Keystroke {
            modifiers: Modifiers {
                control: true,
                ..Modifiers::default()
            },
            key: key.into(),
            key_char: None,
        }
    }
}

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
    /// Give field `id` the keyboard and do `command` there, as its key would.
    Edit { id: String, command: FieldEdit },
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
            FocusCommand::Edit { id, command } => {
                let Some(state) = self.inputs.get(&id) else {
                    eprintln!("[mirin-metal] edit: no field {id:?}");
                    return;
                };
                window.focus(&state.focus.clone(), cx);
                // Once this view is no longer being updated: the key reaches it again.
                let keystroke = command.keystroke();
                window.defer(cx, move |window, cx| {
                    window.dispatch_keystroke(keystroke, cx);
                });
            }
        }
    }
}
