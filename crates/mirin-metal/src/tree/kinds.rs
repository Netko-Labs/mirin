//! A node read by its `type`.

use serde::de::Deserializer;
use serde::Deserialize;

use super::tagged::{self, Tagged};
use super::NodeSpec;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    View,
    Text,
    Input,
    Svg,
    Image,
    Dots,
    TextGrid,
    Embed,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parent<P, C> {
    #[serde(default)]
    props: P,
    #[serde(default = "Vec::new")]
    children: Vec<C>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Leaf<P> {
    props: P,
}

impl<'de> Deserialize<'de> for NodeSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        tagged::deserialize(deserializer)
    }
}

impl<'de> Tagged<'de> for NodeSpec {
    const TAG: &'static str = "type";
    type Kind = Kind;

    fn fields<D: Deserializer<'de>>(kind: Kind, rest: D) -> Result<Self, D::Error> {
        Ok(match kind {
            Kind::View => {
                let Parent { props, children } = Parent::deserialize(rest)?;
                NodeSpec::View { props, children }
            }
            Kind::Text => {
                let Parent { props, children } = Parent::deserialize(rest)?;
                NodeSpec::Text { props, children }
            }
            Kind::Input => {
                let Leaf { props } = Leaf::deserialize(rest)?;
                NodeSpec::Input { props }
            }
            Kind::Svg => {
                let Leaf { props } = Leaf::deserialize(rest)?;
                NodeSpec::Svg { props }
            }
            Kind::Image => {
                let Leaf { props } = Leaf::deserialize(rest)?;
                NodeSpec::Image { props }
            }
            Kind::Dots => {
                let Leaf { props } = Leaf::deserialize(rest)?;
                NodeSpec::Dots { props }
            }
            Kind::TextGrid => {
                let Leaf { props } = Leaf::deserialize(rest)?;
                NodeSpec::TextGrid { props }
            }
            Kind::Embed => {
                let Leaf { props } = Leaf::deserialize(rest)?;
                NodeSpec::Embed { props }
            }
        })
    }

    fn buffered<D: Deserializer<'de>>(whole: D) -> Result<Self, D::Error> {
        // The derived one: an inherent function comes before the trait's.
        NodeSpec::deserialize(whole)
    }
}
