//! Props recognised by their bytes.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHasher};
use serde::Deserialize;

use crate::tree::{Look, NodeId};

/// More looks than an app shows at a time; at this many all are let go, and
/// the nodes that have them keep them.
const MOST_SEEN: usize = 256;
const MOST_TEXTS: usize = 4 * MOST_SEEN;

pub(super) struct Known<P> {
    seen: Vec<Seen<P>>,
    /// None for what came once: props of one node alone (its name, a bar's
    /// width) are not worth keeping.
    by_text: FxHashMap<u64, Option<usize>>,
    last: usize,
}

/// Props as they were written, without the id.
struct Seen<P> {
    /// Up to the id's opening quote, that included; all of it without an id.
    head: Box<str>,
    /// From the id's closing quote.
    tail: Option<Box<str>>,
    props: Arc<P>,
    /// What followed these props the last time: the next card's, after a card's.
    next: usize,
}

impl<P> Default for Known<P> {
    fn default() -> Self {
        Self {
            seen: Vec::new(),
            by_text: FxHashMap::default(),
            last: 0,
        }
    }
}

impl<P: for<'de> Deserialize<'de>> Known<P> {
    /// The props `text` starts with, and what comes after them.
    pub(super) fn read<'a>(&mut self, text: &'a str) -> Option<(Look<P>, &'a str)> {
        let guess = self.seen.get(self.last).map_or(0, |seen| seen.next);
        if let Some(found) = self.seen.get(guess).and_then(|seen| seen.read(text)) {
            self.last = guess;
            return Some(found);
        }
        let written = Written::find(text)?;
        let key = written.key();
        let before = self.by_text.get(&key).copied();
        if let Some(Some(at)) = before {
            if let Some(found) = self.seen[at].read(text) {
                self.follow(at);
                return Some(found);
            }
        }
        let look: Look<P> = serde_json::from_str(&text[..written.end]).ok()?;
        // An id the scan does not see: `"\u0069d"`, or a space after the colon.
        if look.id.is_some() != written.tail.is_some() {
            return None;
        }
        if self.seen.len() == MOST_SEEN || self.by_text.len() == MOST_TEXTS {
            *self = Self::default();
        }
        let at = before.map(|_| self.seen.len());
        self.by_text.insert(key, at);
        if let Some(at) = at {
            self.seen.push(Seen {
                head: written.head.into(),
                tail: written.tail.map(Into::into),
                props: Arc::clone(look.props()),
                next: at,
            });
            self.follow(at);
        }
        Some((look, &text[written.end..]))
    }

    fn follow(&mut self, at: usize) {
        self.seen[self.last].next = at;
        self.last = at;
    }
}

impl<P> Seen<P> {
    /// Equal bytes on both sides of a plain string are equal props: `head` was
    /// read as JSON once, and ends inside the string.
    fn read<'a>(&self, text: &'a str) -> Option<(Look<P>, &'a str)> {
        let rest = text.strip_prefix(&*self.head)?;
        let Some(tail) = &self.tail else {
            return Some((Look::new(None, Arc::clone(&self.props)), rest));
        };
        let (id, rest) = plain(rest)?;
        let rest = rest.strip_prefix(&**tail)?;
        let id = Some(NodeId::from(id));
        Some((Look::new(id, Arc::clone(&self.props)), rest))
    }
}

/// The rest of a string without escapes, and what is from its closing quote.
fn plain(text: &str) -> Option<(&str, &str)> {
    let end = text
        .bytes()
        .position(|byte| matches!(byte, b'"' | b'\\' | 0..=31))?;
    (text.as_bytes()[end] == b'"').then(|| text.split_at(end))
}

/// Where an object ends and where its own `id` is, in valid JSON: serde reads
/// the object before any of this is kept.
struct Written<'a> {
    head: &'a str,
    tail: Option<&'a str>,
    end: usize,
}

impl<'a> Written<'a> {
    fn find(text: &'a str) -> Option<Self> {
        let bytes = text.as_bytes();
        let (mut at, mut depth) = (0, 0);
        let mut id = None;
        loop {
            match bytes.get(at)? {
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'"' => {
                    if depth == 1 && id.is_none() && text[at..].starts_with(r#""id":""#) {
                        at += r#""id":""#.len();
                        let start = at;
                        at += plain(&text[at..])?.0.len();
                        id = Some((start, at));
                    } else {
                        at += 1;
                        while bytes.get(at)? != &b'"' {
                            at += if bytes[at] == b'\\' { 2 } else { 1 };
                        }
                    }
                }
                _ if depth == 0 => return None,
                _ => {}
            }
            at += 1;
        }
        let end = at + 1;
        let (head, tail) = match id {
            Some((start, stop)) => (&text[..start], Some(&text[stop..end])),
            None => (&text[..end], None),
        };
        Some(Self { head, tail, end })
    }

    fn key(&self) -> u64 {
        let mut hasher = FxHasher::default();
        (self.head, self.tail).hash(&mut hasher);
        hasher.finish()
    }
}
