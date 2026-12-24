//! Reading what names its kind in a field: a node's `type`, a patch op's `op`.
//!
//! For an internally tagged enum serde copies everything inside into a buffer
//! before it chooses the variant, at each level: a leaf five views deep is
//! copied six times. Drivers write the tag first, so the rest is read here
//! straight into the variant. A tag that comes later is read serde's way.

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeSeed, Deserializer, Error, IntoDeserializer, MapAccess, Visitor};
use serde::Deserialize;

pub(crate) trait Tagged<'de>: Sized {
    const TAG: &'static str;
    type Kind: Deserialize<'de>;

    /// The fields after a tag that came first.
    fn fields<D: Deserializer<'de>>(kind: Self::Kind, rest: D) -> Result<Self, D::Error>;

    /// Serde's derive, kept beside this one by `#[serde(remote = "Self")]`.
    fn buffered<D: Deserializer<'de>>(whole: D) -> Result<Self, D::Error>;
}

pub(crate) fn deserialize<'de, T: Tagged<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    deserializer.deserialize_map(TagFirst(PhantomData))
}

struct TagFirst<T>(PhantomData<T>);

impl<'de, T: Tagged<'de>> Visitor<'de> for TagFirst<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "an object with a `{}`", T::TAG)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<T, A::Error> {
        match map.next_key_seed(FirstKey(T::TAG))? {
            Some(None) => {
                let kind = map.next_value()?;
                T::fields(kind, MapAccessDeserializer::new(map))
            }
            first => T::buffered(MapAccessDeserializer::new(Again {
                first: first.flatten(),
                map,
            })),
        }
    }
}

/// Reads a key: none when it is the tag.
struct FirstKey(&'static str);

impl<'de> DeserializeSeed<'de> for FirstKey {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(self, key: D) -> Result<Self::Value, D::Error> {
        key.deserialize_str(self)
    }
}

impl Visitor<'_> for FirstKey {
    type Value = Option<String>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a key")
    }

    fn visit_str<E: Error>(self, key: &str) -> Result<Self::Value, E> {
        Ok((key != self.0).then(|| key.to_owned()))
    }
}

/// A map whose first key was read already.
struct Again<A> {
    first: Option<String>,
    map: A,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for Again<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        match self.first.take() {
            Some(key) => seed.deserialize(key.into_deserializer()).map(Some),
            None => self.map.next_key_seed(seed),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, A::Error> {
        self.map.next_value_seed(seed)
    }
}

#[cfg(test)]
mod tests {
    use crate::tree::NodeSpec;
    use crate::{parse_patch, parse_tree, PatchOp};

    use super::Tagged;

    fn buffered<'a, T: Tagged<'a>>(json: &'a str) -> Result<T, String> {
        let mut json = serde_json::Deserializer::from_str(json);
        T::buffered(&mut json).map_err(|error| error.to_string())
    }

    /// `tag` first, last and between the `fields`, all read as serde's derive reads them.
    fn each_order(tag: &str, fields: &[&str]) -> Vec<String> {
        (0..=fields.len())
            .map(|at| {
                let mut all = fields.to_vec();
                all.insert(at, tag);
                format!("{{{}}}", all.join(","))
            })
            .collect()
    }

    #[test]
    fn a_node_is_the_same_wherever_its_type_is() {
        let leaf = r#"{"children":["a","b"],"type":"text","props":{"id":"2"}}"#;
        for (tag, fields) in [
            (
                "view",
                vec![
                    r#""props":{"id":"1","gap":2}"#.to_owned(),
                    format!(r#""children":[{leaf}]"#),
                ],
            ),
            ("view", vec![]),
            ("text", vec![r#""children":["\"\u754c"]"#.to_owned()]),
            (
                "input",
                vec![r#""props":{"id":"f","value":"x"}"#.to_owned()],
            ),
            ("svg", vec![r#""props":{"markup":"<svg/>"}"#.to_owned()]),
            ("image", vec![r#""props":{"src":"/a.png"}"#.to_owned()]),
            (
                "textgrid",
                vec![r#""props":{"columns":4,"cellHeight":18,"lines":[]}"#.to_owned()],
            ),
        ] {
            let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
            let orders = each_order(&format!(r#""type":"{tag}""#), &fields);
            let expected = buffered::<NodeSpec>(&orders[0]).expect("a node");
            for json in orders {
                assert_eq!(parse_tree(&json).expect("a node"), expected, "{json}");
            }
        }
    }

    #[test]
    fn an_op_is_the_same_wherever_its_op_is() {
        for (tag, fields) in [
            (
                "insert",
                vec![r#""parent":"1""#, r#""node":{"props":{},"type":"view"}"#],
            ),
            (
                "move",
                vec![r#""id":"2""#, r#""parent":"1""#, r#""before":"3""#],
            ),
            ("remove", vec![r#""id":"2""#]),
            ("set", vec![r#""id":"2""#, r#""node":{"type":"view"}"#]),
        ] {
            let orders = each_order(&format!(r#""op":"{tag}""#), &fields);
            let expected = vec![buffered::<PatchOp>(&orders[0]).expect("an op")];
            for op in orders {
                let line = format!(r#"{{"patch":[{op}]}}"#);
                assert_eq!(parse_patch(&line).expect("an op"), expected, "{line}");
            }
        }
    }

    #[test]
    fn what_a_node_does_not_have_is_refused_wherever_its_type_is() {
        for (tag, fields) in [
            (r#""type":"view""#, vec![r#""bogus":1"#]),
            (r#""type":"view""#, vec![r#""props":{"bogus":1}"#]),
            (r#""type":"view""#, vec![r#""children":["words"]"#]),
            (r#""type":"view""#, vec![r#""props":{}"#, r#""props":{}"#]),
            (r#""type":"view""#, vec![r#""type":"view""#]),
            (r#""type":"text""#, vec![r#""children":[1]"#]),
            (r#""type":"input""#, vec![]),
            (r#""type":"input""#, vec![r#""props":{"value":"x"}"#]),
            (r#""type":"svg""#, vec![r#""props":{}"#, r#""children":[]"#]),
            (r#""type":"canvas""#, vec![r#""props":{}"#]),
            (r#""type":1"#, vec![r#""props":{}"#]),
            (r#""props":{}"#, vec![]),
        ] {
            for json in each_order(tag, &fields) {
                assert!(buffered::<NodeSpec>(&json).is_err(), "{json}");
                assert!(parse_tree(&json).is_err(), "{json}");
            }
        }
        assert!(parse_tree("{}").is_err());
        let error = parse_tree(r#"{"type":"view","bogus":1}"#).unwrap_err();
        assert!(
            error.to_string().starts_with("unknown field `bogus`"),
            "{error}"
        );
    }
}
