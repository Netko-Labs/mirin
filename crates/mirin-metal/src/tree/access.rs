//! What a node says to assistive technology (`access/`): React Native's
//! accessibility props as the driver sends them.

use serde::Deserialize;

/// A node's role, name and state for the accessibility tree (`access/`):
/// React Native's `accessibilityRole`, `accessibilityLabel`,
/// `accessibilityState`, `accessibilityValue` and
/// `accessibilityLiveRegion`, and the relations ARIA names by id.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct AccessProps {
    /// `button`, `combobox`, `listbox`, `option`, `group`, `status`, … (`access/roles.rs` `role_of`).
    pub role: Option<String>,
    /// What it is called; for a view, it stands for the text inside it.
    pub label: Option<String>,
    pub selected: Option<bool>,
    /// A checkbox's, a radio's, a switch's: on, off, or `"mixed"`.
    pub checked: Option<Tristate>,
    /// A toggle button's: pressed, not, or `"mixed"`.
    pub pressed: Option<Tristate>,
    pub expanded: Option<bool>,
    pub disabled: Option<bool>,
    /// What was entered is not accepted (a form's field).
    pub invalid: Option<bool>,
    /// It must be filled before a form is sent.
    pub required: Option<bool>,
    /// It can be read and not changed.
    pub readonly: Option<bool>,
    /// More than one of its options can be selected (a list box, a tree).
    pub multiselectable: Option<bool>,
    pub orientation: Option<Orientation>,
    /// A slider's, a progress bar's, a spin button's value and range.
    pub value: Option<AccessValue>,
    /// `polite` or `assertive`: a change to it is announced.
    pub live: Option<String>,
    /// The nodes that name it, by their `nativeId`; ids that name nothing are left out.
    pub labelled_by: Vec<String>,
    /// The nodes that describe it, by their `nativeId`.
    pub described_by: Vec<String>,
    /// The nodes it controls (a tab its panel, a combo box its list), by their `nativeId`.
    pub controls: Vec<String>,
}

/// On, off, or neither (ARIA's `mixed`): a checkbox over some of its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Tristate {
    Bool(bool),
    Mixed(Mixed),
}

/// The one word a `Tristate` takes besides true and false.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mixed {
    Mixed,
}

impl Tristate {
    /// Whether it is on (`true`; not `"mixed"`).
    pub(crate) fn is_on(self) -> bool {
        self == Tristate::Bool(true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Horizontal,
    Vertical,
}

/// React Native's `accessibilityValue`: a range and where it stands in it,
/// and the words for it (`"40%"`, `"3 of 10"`), which win over the number.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AccessValue {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub now: Option<f64>,
    pub text: Option<String>,
}
