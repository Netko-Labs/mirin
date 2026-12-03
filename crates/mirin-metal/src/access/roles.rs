//! What a role's name means to AccessKit, and how an element's state, value
//! and actions are said on its node: React Native's and ARIA's words for
//! roles, `accessibilityState`, `accessibilityValue`.

use accesskit::{Action, Invalid, Live, Node, Role, Toggled};

use crate::tree::{AccessProps, AccessValue, Orientation, Tristate};

/// Named by a host binary that takes the roles, states, values, relations
/// and `onAccessAction` of this module and `relations.rs`; its `protocol`
/// line says `"accessRoles": true` too, and one from before refuses a tree
/// with any of them.
pub const ACCESS_ROLES_MARKER: &str = "MIRIN_METAL_ACCESS_ROLES";

/// A role's name, as the driver says it (React Native's and ARIA's words).
pub(crate) fn role_of(name: &str) -> Option<Role> {
    Some(match name {
        "button" => Role::Button,
        "link" => Role::Link,
        "combobox" => Role::ComboBox,
        "listbox" => Role::ListBox,
        "option" => Role::ListBoxOption,
        "list" => Role::List,
        "listitem" => Role::ListItem,
        "group" => Role::Group,
        "status" => Role::Status,
        "alert" => Role::Alert,
        "heading" | "header" => Role::Heading,
        "switch" => Role::Switch,
        "checkbox" => Role::CheckBox,
        "radio" => Role::RadioButton,
        "radiogroup" => Role::RadioGroup,
        "image" => Role::Image,
        "text" => Role::Label,
        "menu" => Role::Menu,
        "menubar" => Role::MenuBar,
        "menuitem" => Role::MenuItem,
        "menuitemcheckbox" => Role::MenuItemCheckBox,
        "menuitemradio" => Role::MenuItemRadio,
        "tab" => Role::Tab,
        "tablist" => Role::TabList,
        "tabpanel" => Role::TabPanel,
        "dialog" => Role::Dialog,
        "search" | "searchbox" => Role::SearchInput,
        "slider" => Role::Slider,
        "progressbar" => Role::ProgressIndicator,
        "spinbutton" => Role::SpinButton,
        // AccessKit's separator (AT-SPI `SEPARATOR`).
        "separator" => Role::Splitter,
        "tooltip" => Role::Tooltip,
        "toolbar" => Role::Toolbar,
        "tree" => Role::Tree,
        "treeitem" => Role::TreeItem,
        _ => return None,
    })
}

/// Roles whose label stands for everything inside them: their text isn't read twice.
pub(crate) fn speaks_for_content(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Link
            | Role::ListBoxOption
            | Role::ListItem
            | Role::Status
            | Role::Alert
            | Role::Heading
            | Role::Switch
            | Role::CheckBox
            | Role::RadioButton
            | Role::Image
            | Role::Label
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::Tab
            | Role::Slider
            | Role::ProgressIndicator
            | Role::Tooltip
    )
}

fn toggled(state: Tristate) -> Toggled {
    match state {
        Tristate::Bool(on) => Toggled::from(on),
        Tristate::Mixed(_) => Toggled::Mixed,
    }
}

/// What `access` says of its node: its name, state and value.
pub(crate) fn apply_state(node: &mut Node, access: &AccessProps) {
    if let Some(label) = access.label.as_deref().filter(|label| !label.is_empty()) {
        node.set_label(label);
    }
    if let Some(selected) = access.selected {
        node.set_selected(selected);
    }
    // A toggle button is pressed (AT-SPI `TOGGLE_BUTTON`, `PRESSED`); a
    // checkbox, a radio, a switch is checked. One node is one or the other.
    if let Some(state) = access.checked.or(access.pressed) {
        node.set_toggled(toggled(state));
    }
    if let Some(expanded) = access.expanded {
        node.set_expanded(expanded);
    }
    if access.disabled == Some(true) {
        node.set_disabled();
    }
    if access.invalid == Some(true) {
        node.set_invalid(Invalid::True);
    }
    if access.required == Some(true) {
        node.set_required();
    }
    if access.readonly == Some(true) {
        node.set_read_only();
    }
    if access.multiselectable == Some(true) {
        node.set_multiselectable();
    }
    match access.orientation {
        Some(Orientation::Horizontal) => node.set_orientation(accesskit::Orientation::Horizontal),
        Some(Orientation::Vertical) => node.set_orientation(accesskit::Orientation::Vertical),
        None => {}
    }
    if let Some(value) = &access.value {
        apply_value(node, value);
    }
    match access.live.as_deref() {
        Some("polite") => node.set_live(Live::Polite),
        Some("assertive") => node.set_live(Live::Assertive),
        _ => {}
    }
}

/// A value and its range (AT-SPI `Value`: `CurrentValue`, `MinimumValue`,
/// `MaximumValue`), and its words (`"40%"`), which are what is read.
/// Numbers that are not finite are left out.
fn apply_value(node: &mut Node, value: &AccessValue) {
    let finite = |number: Option<f64>| number.filter(|number| number.is_finite());
    if let Some(now) = finite(value.now) {
        node.set_numeric_value(now);
    }
    if let Some(min) = finite(value.min) {
        node.set_min_numeric_value(min);
    }
    if let Some(max) = finite(value.max) {
        node.set_max_numeric_value(max);
    }
    if let Some(text) = value.text.as_deref().filter(|text| !text.is_empty()) {
        node.set_value(text);
    }
}

/// A view a screen reader may raise or lower (`onAccessAction`): AT-SPI's
/// `increment` and `decrement` actions, and `SetCurrentValue`, which goes
/// one step toward the value asked (`tree::Targets::request`).
pub(crate) fn add_adjust(node: &mut Node) {
    node.add_action(Action::Increment);
    node.add_action(Action::Decrement);
}
