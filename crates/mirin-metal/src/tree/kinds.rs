//! A node read by its `type`.

use serde::de::Deserializer;
use serde::Deserialize;

use super::tagged::{self, Tagged};
use super::{read, Look, NodeSpec, TextProps, ViewProps, Words};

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
struct View {
    #[serde(default)]
    props: Look<ViewProps>,
    #[serde(default)]
    children: Vec<NodeSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    #[serde(default)]
    props: Look<TextProps>,
    #[serde(default, rename = "children", deserialize_with = "read::concatenated")]
    words: Words,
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
                let View { props, children } = View::deserialize(rest)?;
                NodeSpec::View { props, children }
            }
            Kind::Text => {
                let Text { props, words } = Text::deserialize(rest)?;
                NodeSpec::Text { props, words }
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
