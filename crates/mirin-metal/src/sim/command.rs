//! What a driver (or a check, or a screen reader through `access/act.rs`)
//! may ask a window to simulate, as the line it sends: `{"sim": {...}}`.

use serde::Deserialize;

use crate::events::AccessAction;

/// What a driver may ask the window to simulate.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum SimCommand {
    /// Click the centre of node `id`, or the point (`x`, `y`) in window pixels.
    Click {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        x: Option<f32>,
        #[serde(default)]
        y: Option<f32>,
    },
    /// One keystroke in GPUI's syntax: `enter`, `ctrl-enter`, `shift-tab`, `a`.
    Key {
        keystroke: String,
    },
    /// Type printable text into whatever has focus.
    Type {
        text: String,
    },
    /// Report the painted bounds of every id'd node as a `layout` event.
    Layout,
    /// Press node `id` at fraction (`fromX`, `fromY`) of its bounds, move to
    /// (`toX`, `toY`), and release: the `pointer` events a drag produces.
    Drag {
        id: String,
        #[serde(rename = "fromX", default = "half")]
        from_x: f32,
        #[serde(rename = "fromY", default = "half")]
        from_y: f32,
        #[serde(rename = "toX", default = "half")]
        to_x: f32,
        #[serde(rename = "toY", default = "half")]
        to_y: f32,
    },
    /// Right-click the centre of node `id` (its `contextmenu`, sent as it
    /// is), or the point (`x`, `y`) in window pixels as a real right press
    /// and release there: the innermost `onContextMenu` view under it takes
    /// it, as the person's would (a right press another surface of the app
    /// passes on, an overlay's that covered this one).
    #[serde(rename = "contextmenu")]
    ContextMenu {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        x: Option<f32>,
        #[serde(default)]
        y: Option<f32>,
    },
    /// Pointer enters (`true`) or leaves (`false`) node `id`.
    Hover {
        id: String,
        hovered: bool,
    },
    /// Move the pointer to the centre of node `id`, or to the point (`x`,
    /// `y`) in window pixels, as a real pointer move: GPUI's hover styles
    /// (`hoverBackground`) and `onHover` respond to it.
    Move {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        x: Option<f32>,
        #[serde(default)]
        y: Option<f32>,
    },
    /// Window management the user would do with the title bar: `zoom`
    /// toggles maximized, `minimize` minimizes. And what the compositor
    /// would do: `deactivate` makes the window count as not the active one
    /// (another window took the keyboard) and `activate` as active again,
    /// so a check, whose window is otherwise always active, can see how an
    /// inactive one draws. A host that takes those two names
    /// `ACTIVATION_MARKER`.
    Window {
        action: String,
    },
    /// Scroll the scrollable node `id` down by `dy` pixels (negative scrolls
    /// up) and right by `dx` (negative scrolls left; a virtualized list
    /// scrolls down only), clamped to its content, as a wheel turn over it
    /// would.
    Scroll {
        id: String,
        #[serde(default)]
        dy: f32,
        #[serde(default)]
        dx: f32,
    },
    /// Give the keyboard to field or `focusable` view `id`, pressing nothing
    /// (a screen reader's focus).
    Focus {
        id: String,
    },
    /// Put `text` in field `id` in place of all it holds, as typing it
    /// would (`edit.rs`): the driver hears a `change`, the caret goes to the
    /// end, and the keyboard stays where it is. An agent's or a screen
    /// reader's `SetTextContents`. A host that takes it names
    /// `FIELD_TEXT_MARKER`.
    SetText {
        id: String,
        text: String,
    },
    /// Put `text` in field `id` in place of its selection (at the caret
    /// when nothing is selected), as typing it would.
    InsertText {
        id: String,
        text: String,
    },
    /// Select field `id`'s chars from `anchor` to `focus` (the caret): a
    /// screen reader's caret or selection, asked for in the field's text
    /// runs. Never a driver's (its selections are UTF-16, `selection` on
    /// the input).
    #[serde(skip)]
    SelectChars {
        id: String,
        anchor: usize,
        focus: usize,
    },
    /// Ask view `id` (with `onAccessAction`) to raise or lower its value, as
    /// a screen reader's `increment` or `decrement` does: the driver hears
    /// an `accessaction`. A host that takes it names `ACCESS_ROLES_MARKER`.
    #[serde(rename = "accessaction")]
    AccessAction {
        id: String,
        action: Step,
    },
    /// Press the left button at the centre of node `id`, or at (`x`, `y`),
    /// through GPUI's real mouse dispatch (`down`), and let it go where the
    /// pointer is (`up`): what a view draws while it is held
    /// (`pressedBackground`) shows between the two, and an `up` over the
    /// view it went down on is a click. A host that takes them names
    /// `STATE_LOOKS_MARKER`.
    Down {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        x: Option<f32>,
        #[serde(default)]
        y: Option<f32>,
    },
    Up,
    /// Answer with a `settled` event once the window has settled: every
    /// tree, patch and simulation sent before this is applied, a frame with
    /// them is drawn, and the window waits for no other (no view is dirty,
    /// no animation asked for a frame). The window's driver handles it
    /// (`drive.rs`); a host that takes it names `SETTLE_MARKER`.
    Settle,
}

/// One step of a value, as a screen reader asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Increment,
    Decrement,
}

impl From<AccessAction> for Step {
    fn from(action: AccessAction) -> Self {
        match action {
            AccessAction::Increment => Step::Increment,
            AccessAction::Decrement => Step::Decrement,
        }
    }
}

impl From<Step> for AccessAction {
    fn from(step: Step) -> Self {
        match step {
            Step::Increment => AccessAction::Increment,
            Step::Decrement => AccessAction::Decrement,
        }
    }
}

fn half() -> f32 {
    0.5
}

/// Named by a host binary that takes the `activate` and `deactivate` window
/// simulations; its `protocol` line says `"activation": true` too.
pub const ACTIVATION_MARKER: &str = "MIRIN_METAL_ACTIVATION";

#[cfg(test)]
mod tests {
    use super::SimCommand;

    #[test]
    fn a_window_is_made_inactive_and_active_by_name() {
        for action in ["deactivate", "activate"] {
            let command: SimCommand =
                serde_json::from_str(&format!(r#"{{"kind":"window","action":"{action}"}}"#))
                    .unwrap();
            assert_eq!(
                command,
                SimCommand::Window {
                    action: action.into()
                }
            );
        }
    }

    #[test]
    fn a_focus_names_its_element() {
        let command: SimCommand = serde_json::from_str(r#"{"kind":"focus","id":"save"}"#).unwrap();
        assert_eq!(command, SimCommand::Focus { id: "save".into() });
    }

    #[test]
    fn a_field_is_set_or_inserted_into_by_name_but_never_selected_in_chars() {
        let set: SimCommand =
            serde_json::from_str(r#"{"kind":"settext","id":"name","text":"Alex"}"#).unwrap();
        assert_eq!(
            set,
            SimCommand::SetText {
                id: "name".into(),
                text: "Alex".into()
            }
        );
        let insert: SimCommand =
            serde_json::from_str(r#"{"kind":"inserttext","id":"name","text":" Kim"}"#).unwrap();
        assert!(matches!(insert, SimCommand::InsertText { .. }));
        let chars = r#"{"kind":"selectchars","id":"name","anchor":0,"focus":1}"#;
        assert!(serde_json::from_str::<SimCommand>(chars).is_err());
    }

    #[test]
    fn a_settle_is_a_command_of_its_own() {
        let command: SimCommand = serde_json::from_str(r#"{"kind":"settle"}"#).unwrap();
        assert_eq!(command, SimCommand::Settle);
    }
}
