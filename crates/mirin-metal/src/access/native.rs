//! NSAccessibility and UI Automation use sumi's per-window AccessKit
//! adapter. Build the same roles, state and text runs as the AT-SPI tree.
//! sumi supplies the element identity, focus, children and scaled geometry.

use std::rc::Rc;

use accesskit::{Action, Node};
use sumi::{prelude::*, Context, Div, Stateful};

use super::{act, text, tree};
use crate::field::Field;
use crate::sim;
use crate::tree::{InputProps, ViewProps};
use crate::window::RootView;

pub(crate) fn view(
    element: Stateful<Div>,
    props: &ViewProps,
    id: &str,
    cx: &Context<RootView>,
) -> Stateful<Div> {
    let Some(role) = tree::view_role(props) else {
        return element;
    };
    let node = tree::view_node(props, role);
    attach(
        element,
        id,
        props.native_id.as_deref(),
        node,
        text::Laid::default(),
        cx,
    )
}

pub(crate) fn input(
    element: Stateful<Div>,
    props: &InputProps,
    field: &Field,
    cx: &Context<RootView>,
) -> Stateful<Div> {
    let (node, runs) = field_content(props, field);
    attach(
        element,
        &props.id,
        props.native_id.as_deref(),
        node,
        runs,
        cx,
    )
}

fn field_content(props: &InputProps, field: &Field) -> (Node, text::Laid) {
    let mut node = tree::field_node(props);
    let key = tree::node_id(&props.id);
    let selection = (field.anchor.unwrap_or(field.cursor), field.cursor);
    let value = if props.secure {
        tree::hidden(&field.buffer)
    } else {
        field.buffer.clone()
    };
    let runs = text::lay(key, &value, Some(selection));
    node.set_value(value);
    if let Some(selection) = runs.selection {
        node.set_text_selection(selection);
    }
    (node, runs)
}

fn attach(
    mut element: Stateful<Div>,
    id: &str,
    native_id: Option<&str>,
    mut node: Node,
    runs: text::Laid,
    cx: &Context<RootView>,
) -> Stateful<Div> {
    let key = tree::node_id(id);
    element = element.role(node.role());
    if let Some(name) = native_id {
        node.set_author_id(name);
    }
    if node.is_disabled() {
        node.clear_actions();
    }
    let mut targets = tree::Targets::default();
    targets.set(key, &node, Some(id));
    if !runs.runs.is_empty() {
        targets.set_runs(key, runs.runs.iter().map(|(id, _)| *id).zip(runs.starts));
    }
    let targets = Rc::new(targets);
    for action in [
        Action::Click,
        Action::Focus,
        Action::SetValue,
        Action::ReplaceSelectedText,
        Action::SetTextSelection,
        Action::Expand,
        Action::Collapse,
        Action::Increment,
        Action::Decrement,
    ] {
        if !node.supports_action(action) {
            continue;
        }
        let root = cx.entity().downgrade();
        let targets = targets.clone();
        element = element.on_a11y_action(action, move |data, window, cx| {
            let Some(request) = targets.request(action, key, data) else {
                return;
            };
            let Some(root) = root.upgrade() else { return };
            // Resolve against current state so a queued action cannot make a
            // field editable after a read-only patch.
            let view = root.read(cx);
            if let Some(action) = sim::resolve(&act::command_for(request), view) {
                let events = view.events.clone();
                sim::perform(action, &events, Some(&root), window, cx);
            }
        });
    }
    element.a11y_synthetic_children(move |builder| {
        let current = builder.parent_node();
        if let Some(bounds) = current.bounds() {
            node.set_bounds(bounds);
        }
        node.set_children(current.children().to_vec());
        *current = node;
        for (id, run) in runs.runs {
            builder.push_child(id, run);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::NodeSpec;

    #[test]
    fn native_text_tracks_the_current_selection_and_never_exposes_a_secret() {
        let NodeSpec::Input { mut props } =
            crate::parse_tree(r#"{"type":"input","props":{"id":"user","value":"stale"}}"#).unwrap()
        else {
            panic!()
        };
        let mut field = Field::new("one\n水");
        field.select(1, 5);
        let (node, runs) = field_content(&props, &field);
        assert_eq!(node.value(), Some("one\n水"));
        assert_eq!(runs.runs.len(), 2);
        let selection = node.text_selection().unwrap();
        assert_eq!(selection.focus.node, runs.runs[1].0);
        assert_eq!(selection.anchor.character_index, 1);
        props.secure = true;
        props.read_only = true;
        let (node, runs) = field_content(&props, &field);
        assert!(node.is_read_only());
        assert!(!node.supports_action(Action::SetValue));
        assert_eq!(node.value(), Some("•••••"));
        assert_eq!(runs.runs[0].1.value(), Some("•••••"));
    }
}
