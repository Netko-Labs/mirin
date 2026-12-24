//! A patch op read by its `op`.

use serde::de::Deserializer;
use serde::Deserialize;

use super::PatchOp;
use crate::tree::tagged::{self, Tagged};
use crate::tree::{NodeId, NodeSpec};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Insert,
    Move,
    Remove,
    Set,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Insert {
    parent: NodeId,
    #[serde(default)]
    before: Option<NodeId>,
    node: Box<NodeSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    id: NodeId,
    parent: NodeId,
    #[serde(default)]
    before: Option<NodeId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    id: NodeId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    id: NodeId,
    node: Box<NodeSpec>,
}

impl<'de> Deserialize<'de> for PatchOp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        tagged::deserialize(deserializer)
    }
}

impl<'de> Tagged<'de> for PatchOp {
    const TAG: &'static str = "op";
    type Kind = Kind;

    fn fields<D: Deserializer<'de>>(kind: Kind, rest: D) -> Result<Self, D::Error> {
        Ok(match kind {
            Kind::Insert => {
                let Insert {
                    parent,
                    before,
                    node,
                } = Insert::deserialize(rest)?;
                PatchOp::Insert {
                    parent,
                    before,
                    node,
                }
            }
            Kind::Move => {
                let Move { id, parent, before } = Move::deserialize(rest)?;
                PatchOp::Move { id, parent, before }
            }
            Kind::Remove => {
                let Remove { id } = Remove::deserialize(rest)?;
                PatchOp::Remove { id }
            }
            Kind::Set => {
                let Set { id, node } = Set::deserialize(rest)?;
                PatchOp::Set { id, node }
            }
        })
    }

    fn buffered<D: Deserializer<'de>>(whole: D) -> Result<Self, D::Error> {
        // The derived one: an inherent function comes before the trait's.
        PatchOp::deserialize(whole)
    }
}
