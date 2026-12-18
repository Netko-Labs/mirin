//! A field a menu opened over. A menu (or any `focusTrap`) takes the
//! keyboard as it appears, so the field that had it loses it, and a field
//! without the keyboard draws no selection: a right click on selected words
//! hid them while their own menu was open, and the keyboard went to the
//! window when it closed. On the Mac a text view keeps its selection and the
//! keyboard through its menu. So the field the trap took the keyboard from is
//! *covered*: it keeps drawing its selection (not its caret) while the trap
//! hides it, and has the keyboard back once nothing hides it, unless
//! something else took the keyboard meanwhile (a sheet's field, the driver).

use sumi::{App, Window};

use crate::window::RootView;

impl RootView {
    /// A trap appeared and is about to take the keyboard: the field that has
    /// it, if one does, is covered.
    pub(super) fn cover_field(&mut self, window: &Window) {
        let field = self
            .inputs
            .iter()
            .find(|(_, state)| state.focus.is_focused(window))
            .map(|(id, _)| id.clone());
        if field.is_some() {
            self.focus.covered = field;
        }
    }

    /// After a new tree's focus is settled: a covered field nothing hides
    /// any more has the keyboard back, if the window itself has it; one that
    /// went is forgotten.
    pub(super) fn uncover_field(&mut self, window: &mut Window, cx: &mut App) {
        let Some(id) = self.focus.covered.clone() else {
            return;
        };
        if !self.inputs.contains_key(&id) {
            self.focus.covered = None;
            return;
        }
        if !self.focus.order.reachable(&id) {
            return;
        }
        self.focus.covered = None;
        if self.focus.root.is_focused(window) {
            let visible = self.focus.visible;
            self.give_keyboard(&id, visible, window, cx);
        }
    }

    /// Whether field `id` is covered: its selection stays drawn.
    pub(crate) fn is_covered(&self, id: &str) -> bool {
        self.focus.covered.as_deref() == Some(id)
    }
}
