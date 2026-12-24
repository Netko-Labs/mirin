//! Looks the host draws for a view's state, with no round trip through the
//! driver (docs/metal.md, "Element tree"): a view's background and border
//! while it is hovered (`hoverBackground`, `hoverBorderColor`) and while
//! the pointer is held down on it (`pressedBackground`, `pressedBorderColor`,
//! GPUI's active style), and a text's color while the nearest view around
//! it with an `id` is hovered (`hoverColor`, GPUI's group hover).
//!
//! Each needs the view to have an `id` (GPUI keeps the hover and the press
//! in the element's state), and a text's needs the text's own `id`, which
//! `@mirinjs/metal` gives every node of a patching host. In a retained
//! subtree (`retain.rs`) a change of either notifies the subtree, which is
//! then drawn again: GPUI's hover styles do, and mirin's sumi makes its
//! active styles do too (`Interactivity::paint_mouse_listeners`).

use sumi::{prelude::*, rgba, Div, ElementId, SharedString, Stateful, StyleRefinement};

use crate::tree::{parse_color, Look, NodeSpec, TextProps, ViewProps};

/// Named by a host binary that draws these looks: a driver checks for it
/// before it sends `pressedBackground`, `hoverBorderColor`,
/// `pressedBorderColor` or a text's `hoverColor` (an older host refuses a
/// tree with them). Its `protocol` line says `"stateLooks": true` too.
pub const STATE_LOOKS_MARKER: &str = "MIRIN_METAL_STATE_LOOKS";

/// Whether a view has a look of its own for a state: it needs an id and a
/// hitbox, as an interactive view does.
pub(crate) fn has_looks(props: &ViewProps) -> bool {
    props.hover_background.is_some()
        || props.pressed_background.is_some()
        || props.hover_border_color.is_some()
        || props.pressed_border_color.is_some()
}

/// A background and a border color, either of which may be left as it is.
fn refine(
    background: Option<u32>,
    border: Option<u32>,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement {
    move |mut style| {
        if let Some(color) = background {
            style = style.bg(rgba(color));
        }
        if let Some(color) = border {
            style = style.border_color(rgba(color));
        }
        style
    }
}

/// The view's looks while hovered and while pressed.
pub(crate) fn apply(mut element: Stateful<Div>, props: &ViewProps) -> Stateful<Div> {
    let color = |value: &Option<String>| value.as_deref().and_then(parse_color);
    let (hover, hover_border) = (
        color(&props.hover_background),
        color(&props.hover_border_color),
    );
    if hover.is_some() || hover_border.is_some() {
        element = element.hover(refine(hover, hover_border));
    }
    let (pressed, pressed_border) = (
        color(&props.pressed_background),
        color(&props.pressed_border_color),
    );
    if pressed.is_some() || pressed_border.is_some() {
        element = element.active(refine(pressed, pressed_border));
    }
    element
}

/// Whether a text under this view, with no view with an `id` between them,
/// has a `hoverColor`: the view is then its texts' group.
pub(crate) fn hovers_texts(children: &[NodeSpec]) -> bool {
    children.iter().any(|child| match child {
        NodeSpec::Text { props, .. } => props.hover_color.is_some(),
        NodeSpec::View { props, children } => props.id.is_none() && hovers_texts(children),
        NodeSpec::Input { .. }
        | NodeSpec::Svg { .. }
        | NodeSpec::Image { .. }
        | NodeSpec::Dots { .. }
        | NodeSpec::TextGrid { .. }
        | NodeSpec::Embed { .. } => false,
    })
}

/// A text's color while `group` (the nearest view around it with an `id`)
/// is hovered; as it was when it has no `hoverColor`, no `id`, or no group.
pub(crate) fn text_hover(
    element: Div,
    props: &Look<TextProps>,
    group: Option<&SharedString>,
) -> sumi::AnyElement {
    let hover = props.hover_color.as_deref().and_then(parse_color);
    match (hover, props.id.as_deref(), group) {
        (Some(color), Some(id), Some(group)) => element
            .id(ElementId::Name(SharedString::from(id.to_owned())))
            .group_hover(group.clone(), move |style| style.text_color(rgba(color)))
            .into_any_element(),
        _ => element.into_any_element(),
    }
}
