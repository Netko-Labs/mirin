//! A node's id beside its props. A wall of 2,500 cards has a handful of looks:
//! nodes with the same props hold them together, and only the id is their own.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::Arc;

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeSeed, Deserializer, Error, IntoDeserializer, MapAccess, Visitor};
use serde::Deserialize;

use super::{NodeId, Words};

/// What a node looks like (`P`, reached through it), and which node it is.
#[derive(Debug, Clone, Default)]
pub struct Look<P> {
    /// Stable identity: patches address the node by it (`patch/`), and a view
    /// needs one for interaction and for scrolling, which keep state.
    pub id: Option<NodeId>,
    props: Arc<P>,
}

impl<P> Look<P> {
    pub fn new(id: Option<NodeId>, props: Arc<P>) -> Self {
        Self { id, props }
    }

    pub fn named(id: impl Into<NodeId>, props: P) -> Self {
        Self::new(Some(id.into()), Arc::new(props))
    }

    /// The props, to share with another node.
    pub(crate) fn props(&self) -> &Arc<P> {
        &self.props
    }
}

impl<P> From<P> for Look<P> {
    fn from(props: P) -> Self {
        Self::new(None, Arc::new(props))
    }
}

impl<P> Deref for Look<P> {
    type Target = P;

    fn deref(&self) -> &P {
        &self.props
    }
}

impl<P: PartialEq> PartialEq for Look<P> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && (Arc::ptr_eq(&self.props, &other.props) || self.props == other.props)
    }
}

/// Takes `id` out of the object as the props are read from it.
impl<'de, P: Deserialize<'de>> Deserialize<'de> for Look<P> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Object(PhantomData))
    }
}

struct Object<P>(PhantomData<P>);

impl<'de, P: Deserialize<'de>> Visitor<'de> for Object<P> {
    type Value = Look<P>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object of props")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Look<P>, A::Error> {
        let mut id = None;
        let props = P::deserialize(MapAccessDeserializer::new(WithoutId { map, id: &mut id }))?;
        Ok(Look::new(id.flatten(), Arc::new(props)))
    }
}

struct WithoutId<'a, A> {
    map: A,
    /// None until the object names one, which may be `null`.
    id: &'a mut Option<Option<NodeId>>,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for WithoutId<'_, A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        loop {
            match self.map.next_key::<Words>()? {
                Some(key) if &*key == "id" => {
                    if self.id.replace(self.map.next_value()?).is_some() {
                        return Err(A::Error::duplicate_field("id"));
                    }
                }
                Some(key) => return seed.deserialize((*key).into_deserializer()).map(Some),
                None => return Ok(None),
            }
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, A::Error> {
        self.map.next_value_seed(seed)
    }
}
