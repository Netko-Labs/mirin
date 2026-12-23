//! What a window publishes while nothing has read the application
//! (`accesskit_unix::unread`): itself, and the element with the keyboard, so
//! a program that follows only the focus (the Dashi shell) still hears where
//! it is. Their ids are the whole tree's. Nobody reads these nodes: a first
//! call waits for the whole tree.

use accesskit::{Action, Node, NodeId, Role, TreeId, TreeUpdate};

use super::published::tree_info;
use super::tree::{node_id, window_node, ROOT};
use crate::patch::Document;
use crate::tree::NodeSpec;

/// A window as published to nobody in particular.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stub {
    title: String,
    focused: Option<NodeId>,
}

impl Stub {
    /// The window `title`, with the keyboard in `focused` where that is an
    /// element which takes it (`published.rs` has the whole tree's rule).
    pub(super) fn new(title: &str, tree: &Document, focused: Option<&str>) -> Self {
        let takes = |element: &&str| match tree.find(element) {
            Some(NodeSpec::View { props, .. }) => props.focusable,
            Some(NodeSpec::Input { .. }) => true,
            _ => false,
        };
        Self {
            title: title.to_owned(),
            focused: focused.filter(takes).map(node_id),
        }
    }

    pub(super) fn update(&self) -> TreeUpdate {
        let children = self.focused.into_iter().collect();
        let mut nodes = vec![(ROOT, window_node(&self.title, children))];
        nodes.extend(self.focused.map(|id| {
            let mut node = Node::new(Role::TextInput);
            node.add_action(Action::Focus);
            (id, node)
        }));
        TreeUpdate {
            nodes,
            tree: Some(tree_info()),
            tree_id: TreeId::ROOT,
            focus: self.focused.unwrap_or(ROOT),
        }
    }
}
