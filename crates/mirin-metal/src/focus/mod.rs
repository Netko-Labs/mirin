//! The keyboard's focus in a window (docs/metal.md, "Focus"). Fields and
//! `focusable` views take it in document order with Tab and Shift+Tab
//! (`order.rs` says where it goes), the arrows move it inside a
//! `focusGroup`, and Space or Enter press the focused view as the key goes
//! down. A ring shows on the focused
//! view only after the keyboard moved focus there, as CSS `:focus-visible`
//! does, and only while the window is active; a press with the pointer
//! hides it and gives the keyboard back to the window.
//!
//! The window itself takes the keyboard (`root`) when no field, key-taking
//! view, or focusable view has it, so keys still arrive: the ones nobody
//! takes go to the last `onWindowKey` view as `windowkey` (Dashi's
//! KeySink). A pointer press never moves focus by itself: GPUI's automatic
//! focus on mouse down is turned off (`pointer.rs`), and fields and
//! key-taking views focus themselves when pressed.

#[cfg(test)]
mod covered_tests;
mod driver;
#[cfg(test)]
mod edit_tests;
mod keys;
mod order;
mod report;
mod ring;
mod state;
#[cfg(test)]
mod tests;

pub use driver::{FieldEdit, FocusCommand, FOCUS_COMMANDS_MARKER};
pub(crate) use keys::key_root;
pub use keys::GROUP_ENDS_MARKER;
pub use report::FOCUS_EVENTS_MARKER;
pub(crate) use ring::{shown_ring, track};
pub(crate) use state::FocusState;
pub use state::FOCUS_MARKER;
