//! Strings a tree has thousands of and that are mostly a few bytes long: the
//! ids of its nodes, the words of its texts.

use std::borrow::Borrow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

use serde::de::{Deserializer, Error, Visitor};
use serde::Deserialize;

/// A node's id. Two words, so an index of ids is small; drivers count nodes in
/// decimal, which stays in place.
pub type NodeId = Short<14>;

/// What a text node says.
pub type Words = Short<22>;

/// A string of up to `N` bytes in place, or a longer one, shared.
#[derive(Clone, PartialEq, Eq)]
pub struct Short<const N: usize>(Kept<N>);

// Which of the two a string is follows from its length alone, and the bytes
// past `len` are 0: equal strings are equal field by field.
#[derive(Clone, PartialEq, Eq)]
enum Kept<const N: usize> {
    Here { len: u8, bytes: [u8; N] },
    Shared(Arc<Box<str>>),
}

impl<const N: usize> Short<N> {
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Kept::Here { len, bytes } => {
                let bytes = &bytes[..usize::from(*len)];
                // SAFETY: `from` copied these `len` bytes from a whole `&str`, and nothing else
                // makes or changes a `Here`.
                unsafe { std::str::from_utf8_unchecked(bytes) }
            }
            Kept::Shared(text) => text,
        }
    }
}

impl<const N: usize> From<&str> for Short<N> {
    fn from(text: &str) -> Self {
        let mut bytes = [0; N];
        match (bytes.get_mut(..text.len()), u8::try_from(text.len())) {
            (Some(here), Ok(len)) => {
                here.copy_from_slice(text.as_bytes());
                Self(Kept::Here { len, bytes })
            }
            _ => Self(Kept::Shared(Arc::new(text.into()))),
        }
    }
}

impl<const N: usize> From<String> for Short<N> {
    fn from(text: String) -> Self {
        Self::from(&*text)
    }
}

impl<const N: usize> Default for Short<N> {
    fn default() -> Self {
        Self::from("")
    }
}

impl<const N: usize> Deref for Short<N> {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

// Hashes as the `str` does, so a map of ids is asked with one.
impl<const N: usize> Borrow<str> for Short<N> {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> Hash for Short<N> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl<const N: usize> PartialEq<str> for Short<N> {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl<const N: usize> fmt::Debug for Short<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Short<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Text<const N: usize>;

        impl<const N: usize> Visitor<'_> for Text<N> {
            type Value = Short<N>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string")
            }

            fn visit_str<E: Error>(self, text: &str) -> Result<Short<N>, E> {
                Ok(text.into())
            }
        }

        deserializer.deserialize_str(Text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_string_is_the_string_it_was_made_from() {
        for text in [
            "",
            "1",
            "12345678901234",
            "123456789012345",
            "界界界界",
            "界界界界界",
            "\0",
        ] {
            let short = NodeId::from(text);
            assert_eq!(short.as_str(), text);
            assert_eq!(short, short.clone());
            let read: NodeId = serde_json::from_str(&serde_json::json!(text).to_string()).unwrap();
            assert_eq!(read, short);
        }
        assert_ne!(NodeId::from(""), NodeId::from("\0"));
        assert_ne!(
            NodeId::from("12345678901234"),
            NodeId::from("123456789012345")
        );
    }

    #[test]
    fn an_id_is_two_words_and_so_is_none() {
        assert_eq!(size_of::<Option<NodeId>>(), 16);
        assert_eq!(size_of::<Option<Words>>(), 24);
    }
}
