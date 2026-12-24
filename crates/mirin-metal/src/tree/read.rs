//! A tree in the shape the drivers write it, read without serde: no spaces,
//! the type first, then the props, then the children. A screen that comes
//! whole is thousands of nodes with a handful of looks, so a node's props are
//! compared with the ones seen before, not read again. Anything else gives
//! None and the caller has serde read the whole line, which also says what is
//! wrong with it: nothing read here is used before all of it is.

mod known;

use std::borrow::Cow;
use std::cell::RefCell;

use serde::{Deserialize, Deserializer};

use super::{Look, NodeSpec, TextProps, ViewProps, Words};
use known::Known;

/// Deeper trees are left to serde, which refuses them at 128 objects and
/// arrays; a view is two.
const DEEPEST: usize = 48;

/// The looks seen, for the thread that reads: ids left out, and shared with
/// every node that has them.
#[derive(Default)]
struct Looks {
    views: Known<ViewProps>,
    texts: Known<TextProps>,
}

thread_local! {
    static LOOKS: RefCell<Looks> = RefCell::default();
}

pub(crate) struct Reader<'a> {
    rest: &'a str,
    /// Children read, until their view is.
    waiting: Vec<NodeSpec>,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(rest: &'a str) -> Self {
        Self {
            rest,
            waiting: Vec::new(),
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.rest.is_empty()
    }

    pub(crate) fn skip(&mut self, words: &str) -> bool {
        let rest = self.rest.strip_prefix(words);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    pub(crate) fn take(&mut self, words: &str) -> Option<()> {
        self.skip(words).then_some(())
    }

    pub(crate) fn starts_with(&self, words: &str) -> bool {
        self.rest.starts_with(words)
    }

    /// What `read` makes of the text here, which it gives back from where it stopped.
    pub(crate) fn read<T>(
        &mut self,
        read: impl FnOnce(&'a str) -> Option<(T, &'a str)>,
    ) -> Option<T> {
        let (value, rest) = read(self.rest)?;
        self.rest = rest;
        Some(value)
    }

    pub(crate) fn node(&mut self) -> Option<NodeSpec> {
        LOOKS.with_borrow_mut(|looks| self.node_at(0, looks))
    }

    fn node_at(&mut self, depth: usize, looks: &mut Looks) -> Option<NodeSpec> {
        if self.skip(r#"{"type":"view","props":"#) {
            let props = self.look(&mut looks.views)?;
            let children = self.children(depth, looks)?;
            self.take("}")?;
            return Some(NodeSpec::View { props, children });
        }
        if self.skip(r#"{"type":"text","props":"#) {
            let props = self.look(&mut looks.texts)?;
            let words = self.words()?;
            self.take("}")?;
            return Some(NodeSpec::Text { props, words });
        }
        // Serde's nodes hold no views here, so none starts its count of 128 again.
        if self.starts_with(r#"{"type":"view""#) {
            return None;
        }
        self.value()
    }

    /// One value, read by serde.
    pub(crate) fn value<T: Deserialize<'a>>(&mut self) -> Option<T> {
        let mut values = serde_json::Deserializer::from_str(self.rest).into_iter();
        let value = values.next()?.ok()?;
        self.rest = self.rest.get(values.byte_offset()..)?;
        Some(value)
    }

    /// A string, copied only when it has escapes.
    pub(crate) fn string(&mut self) -> Option<Cow<'a, str>> {
        let body = self.rest.strip_prefix('"')?;
        let end = body
            .bytes()
            .position(|byte| matches!(byte, b'"' | b'\\' | 0..=31))?;
        match body.as_bytes()[end] {
            b'"' => {
                self.rest = &body[end + 1..];
                Some(Cow::Borrowed(&body[..end]))
            }
            b'\\' => self.value().map(Cow::Owned),
            _ => None,
        }
    }

    fn look<P: for<'de> Deserialize<'de>>(&mut self, known: &mut Known<P>) -> Option<Look<P>> {
        self.read(|text| known.read(text))
    }

    fn children(&mut self, depth: usize, looks: &mut Looks) -> Option<Vec<NodeSpec>> {
        if !self.skip(r#","children":["#) || self.skip("]") {
            return Some(Vec::new());
        }
        if depth == DEEPEST {
            return None;
        }
        let first = self.waiting.len();
        loop {
            let child = self.node_at(depth + 1, looks)?;
            self.waiting.push(child);
            if self.skip("]") {
                return Some(self.waiting.drain(first..).collect());
            }
            self.take(",")?;
        }
    }

    fn words(&mut self) -> Option<Words> {
        if !self.skip(r#","children":["#) || self.skip("]") {
            return Some(Words::default());
        }
        let first = self.string()?;
        if self.skip("]") {
            return Some(Words::from(&*first));
        }
        let mut all = first.into_owned();
        while !self.skip("]") {
            self.take(",")?;
            all.push_str(&self.string()?);
        }
        Some(Words::from(&*all))
    }
}

/// Serde's way to the same words.
pub(super) fn concatenated<'de, D: Deserializer<'de>>(children: D) -> Result<Words, D::Error> {
    let children = Vec::<Cow<str>>::deserialize(children)?;
    Ok(match &children[..] {
        [only] => Words::from(&**only),
        _ => Words::from(&*children.concat()),
    })
}

#[cfg(test)]
mod tests;
