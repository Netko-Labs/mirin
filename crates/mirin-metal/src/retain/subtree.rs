//! What a subtree is, as far as keeping it goes: worked out from the nodes
//! alone, and remembered by the patch index until a patch changes it
//! (`patch::Document::subtree_memo`).

use super::pure_view;
use crate::patch::Document;
use crate::tree::{Look, NodeSpec, ViewProps};

/// The fewest nodes a subtree has to be worth keeping: each kept subtree
/// costs some bookkeeping per frame it is drawn.
const MIN_NODES: u8 = 4;

/// What a text grid counts as: one node that draws what many did, so a view
/// with nothing but one is worth keeping (a terminal's row, `text_grid.rs`).
const GRID_NODES: u8 = MIN_NODES - 1;

/// What a field counts as: the view around one is worth keeping.
const FIELD_NODES: u8 = MIN_NODES - 1;

/// The most nodes a subtree with a field in it is kept with: it is built in
/// every whole frame, and with each letter, whatever else is in it.
const LIVE_MOST: u8 = 64;

/// What a subtree holds that decides how its kept drawing may be used.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Traits {
    /// Renders from its content alone, but for what fields hold: it can be
    /// kept at all.
    pub(super) pure: bool,
    /// Holds a field, whose text, caret and focus are the renderer's: kept
    /// only to be drawn alone when the field changed (`sumi::Retained::live`).
    pub(super) live: bool,
    /// No view inside watches its layout (`onLayout` hears of every move,
    /// which a drawing copied elsewhere would not tell it of).
    pub(super) movable: bool,
    /// No view inside reports hovers (`onHover` must hear the pointer left
    /// though the view scrolled away from under it).
    pub(super) skippable: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Subtree {
    pub(super) traits: Traits,
    /// How many nodes it has, as far as `u8` counts.
    nodes: u8,
}

impl Subtree {
    /// One that can't be kept: nothing else about it matters, nor does what
    /// more there is in it.
    const IMPURE: Self = Self {
        traits: Traits {
            pure: false,
            live: false,
            movable: false,
            skippable: false,
        },
        nodes: 0,
    };

    /// The node's own part, without its children's.
    pub(crate) fn own(node: &NodeSpec) -> Self {
        match node {
            NodeSpec::View { props, children } => Self::own_view(props, children),
            NodeSpec::Input { .. } => Self {
                traits: Traits {
                    pure: true,
                    live: true,
                    movable: false,
                    skippable: false,
                },
                nodes: FIELD_NODES,
            },
            // An embed's producer can wake the window with a new picture
            // without changing the tree.
            NodeSpec::Embed { .. } => Self::IMPURE,
            NodeSpec::TextGrid { .. } => Self::leaf(GRID_NODES),
            _ => Self::leaf(1),
        }
    }

    fn leaf(nodes: u8) -> Self {
        Self {
            traits: Traits {
                pure: true,
                live: false,
                movable: true,
                skippable: true,
            },
            nodes,
        }
    }

    pub(crate) fn own_view(props: &Look<ViewProps>, children: &[NodeSpec]) -> Self {
        if !pure_view(props, children) {
            return Self::IMPURE;
        }
        Self {
            traits: Traits {
                pure: true,
                live: false,
                movable: !props.on_layout,
                skippable: !props.on_hover,
            },
            nodes: 1,
        }
    }

    pub(super) fn and(self, other: Self) -> Self {
        if !(self.traits.pure && other.traits.pure) {
            return Self::IMPURE;
        }
        let nodes = self.nodes.saturating_add(other.nodes);
        let live = self.traits.live || other.traits.live;
        if live && nodes > LIVE_MOST {
            return Self::IMPURE;
        }
        Self {
            traits: Traits {
                pure: true,
                live,
                movable: self.traits.movable && other.traits.movable,
                skippable: self.traits.skippable && other.traits.skippable,
            },
            nodes,
        }
    }

    /// The whole subtree under a view of `doc`.
    pub(super) fn of_view(props: &Look<ViewProps>, children: &[NodeSpec], doc: &Document) -> Self {
        let memo = props.id.as_deref().and_then(|id| doc.subtree_memo(id));
        if let Some(known) = memo.and_then(std::cell::Cell::get) {
            return known;
        }
        let mut all = Self::own_view(props, children);
        for child in children {
            if !all.traits.pure {
                break;
            }
            all = all.and(match child {
                NodeSpec::View { props, children } => Self::of_view(props, children, doc),
                leaf => Self::own(leaf),
            });
        }
        if let Some(memo) = memo {
            memo.set(Some(all));
        }
        all
    }

    pub(super) fn is_worth_keeping(self) -> bool {
        self.traits.pure && self.nodes >= MIN_NODES
    }
}
