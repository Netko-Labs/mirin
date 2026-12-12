//! Relations by name (`accessibilityLabelledBy`, `accessibilityDescribedBy`,
//! `accessibilityControls`): a node names others by their `nativeId`, and
//! they are laid over its node as it is handed over, resolved against the
//! tree as published.
//!
//! - A name that no node has is left out: AccessKit looks every relation
//!   up and does not expect one that leads nowhere (its consumer unwraps
//!   them), so one is never handed over. When a node named comes or goes,
//!   or its words change, the nodes that name it are handed over again in
//!   the same update.
//! - Labelled by: AccessKit's `labelled_by`, and the named nodes' words as
//!   the node's label when it has none of its own (AccessKit reads only a
//!   label or a text's value from them, and a view that is only named has
//!   neither: its words are its texts').
//! - Described by: the named nodes' words as the node's description, which
//!   AT-SPI gives as `Description` (AccessKit's `described_by` reaches no
//!   screen reader on Linux).
//! - Controls: AccessKit's `controls` (AT-SPI `CONTROLLER_FOR`).

use std::collections::HashMap;

use accesskit::{Node, NodeId, Role};

use super::published::Kept;
use crate::tree::AccessProps;

/// How deep a named node's words are looked for.
const WORDS_DEPTH: usize = 8;

/// The relations a node's element says, by name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Said {
    labelled_by: Vec<String>,
    described_by: Vec<String>,
    controls: Vec<String>,
}

impl Said {
    /// What `access` says, if it says any.
    pub(super) fn of(access: Option<&AccessProps>) -> Option<Said> {
        let access = access?;
        let said = Said {
            labelled_by: access.labelled_by.clone(),
            described_by: access.described_by.clone(),
            controls: access.controls.clone(),
        };
        (said != Said::default()).then_some(said)
    }
}

/// What a node's relations come to now, laid over it.
#[derive(Debug, Clone, PartialEq, Default)]
struct Resolved {
    labelled_by: Vec<NodeId>,
    label: Option<String>,
    description: Option<String>,
    controls: Vec<NodeId>,
}

/// Every name and every relation in the published tree.
#[derive(Default)]
pub(super) struct Relations {
    /// Name → the node that has it (the last one named so).
    names: HashMap<Box<str>, NodeId>,
    /// Node → its name.
    named: HashMap<NodeId, Box<str>>,
    /// Node → what its element says of others.
    said: HashMap<NodeId, Said>,
    /// Node → what that came to when it was last handed over.
    resolved: HashMap<NodeId, Resolved>,
}

impl Relations {
    /// Node `id` was made again: its name and what it says now.
    pub(super) fn note(&mut self, id: NodeId, name: Option<&str>, said: Option<Said>) {
        if self.named.get(&id).map(AsRef::as_ref) != name {
            self.unname(id);
            if let Some(name) = name {
                self.names.insert(name.into(), id);
                self.named.insert(id, name.into());
            }
        }
        match said {
            Some(said) => {
                self.said.insert(id, said);
            }
            None => {
                self.said.remove(&id);
                self.resolved.remove(&id);
            }
        }
    }

    /// Node `id` left the tree.
    pub(super) fn forget(&mut self, id: NodeId) {
        self.unname(id);
        self.said.remove(&id);
        self.resolved.remove(&id);
    }

    fn unname(&mut self, id: NodeId) {
        if let Some(name) = self.named.remove(&id) {
            if self.names.get(&name) == Some(&id) {
                // Another node with the same `nativeID` keeps the name.
                match self.named.iter().find(|(_, other)| **other == name) {
                    Some((other, _)) => {
                        let other = *other;
                        self.names.insert(name, other);
                    }
                    None => {
                        self.names.remove(&name);
                    }
                }
            }
        }
    }

    /// The nodes whose relations come to something else than when they
    /// were last handed over (a node named came or went, or its words
    /// changed): they go in this update.
    pub(super) fn resolve(&mut self, kept: &HashMap<NodeId, Kept>) -> Vec<NodeId> {
        let mut changed = Vec::new();
        for (id, said) in &self.said {
            let now = self.resolve_one(said, kept);
            if self.resolved.get(id) != Some(&now) {
                self.resolved.insert(*id, now);
                changed.push(*id);
            }
        }
        changed
    }

    fn resolve_one(&self, said: &Said, kept: &HashMap<NodeId, Kept>) -> Resolved {
        let nodes = |names: &[String]| -> Vec<NodeId> {
            names
                .iter()
                .filter_map(|name| self.names.get(name.as_str()).copied())
                .filter(|id| kept.contains_key(id))
                .collect()
        };
        let labelled_by = nodes(&said.labelled_by);
        let described_by = nodes(&said.described_by);
        Resolved {
            label: words_of_all(&labelled_by, kept),
            description: words_of_all(&described_by, kept),
            labelled_by,
            controls: nodes(&said.controls),
        }
    }

    /// Whether the nodes that label node `id` name it.
    pub(super) fn names(&self, id: NodeId) -> bool {
        self.resolved
            .get(&id)
            .is_some_and(|resolved| resolved.label.is_some())
    }

    /// Lay node `id`'s relations over it, as they were last resolved.
    pub(super) fn apply(&self, id: NodeId, node: &mut Node) {
        let Some(resolved) = self.resolved.get(&id) else {
            return;
        };
        if !resolved.labelled_by.is_empty() {
            node.set_labelled_by(resolved.labelled_by.clone());
        }
        if node.label().is_none() {
            if let Some(label) = &resolved.label {
                node.set_label(label.as_str());
            }
        }
        if let Some(description) = &resolved.description {
            node.set_description(description.as_str());
        }
        if !resolved.controls.is_empty() {
            node.set_controls(resolved.controls.clone());
        }
    }
}

/// The words of `ids`, one after the other; none when they have none.
fn words_of_all(ids: &[NodeId], kept: &HashMap<NodeId, Kept>) -> Option<String> {
    words_under(ids, kept, WORDS_DEPTH)
}

/// What a node says: its label, a text's words, else the words under it.
fn words_of(id: NodeId, kept: &HashMap<NodeId, Kept>, depth: usize) -> Option<String> {
    let node = &kept.get(&id)?.base;
    if let Some(label) = node.label().filter(|label| !label.is_empty()) {
        return Some(label.to_owned());
    }
    if node.role() == Role::Label {
        return node.value().map(str::to_owned);
    }
    if depth == 0 {
        return None;
    }
    words_under(node.children(), kept, depth - 1)
}

fn words_under(ids: &[NodeId], kept: &HashMap<NodeId, Kept>, depth: usize) -> Option<String> {
    let words: Vec<String> = ids
        .iter()
        .filter_map(|id| words_of(*id, kept, depth))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}
