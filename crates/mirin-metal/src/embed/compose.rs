//! An input method composing in an embed: what the window's input method
//! does (`InputHandler`, `surface.rs`) as the messages the producer is sent.
//! The producer keeps its own text and draws the composition in it, so the
//! host keeps only the composition, to end or type it.

use super::protocol::{text_chunks, TextValue, ToProducer};

/// The composition the producer was told to show, if any.
#[derive(Debug, Default)]
pub(crate) struct Composition {
    marked: Option<String>,
}

impl Composition {
    /// The composition's length in UTF-16 units, 0 without one.
    pub(crate) fn len_utf16(&self) -> usize {
        self.marked
            .as_deref()
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub(crate) fn is_composing(&self) -> bool {
        self.marked.is_some()
    }

    /// Shows `text`, the caret `cursor` UTF-16 units into it (its end when
    /// not said); empty ends the composition without typing it.
    pub(crate) fn compose(&mut self, text: &str, cursor: Option<usize>) -> Vec<ToProducer> {
        if text.is_empty() {
            return self.cancel();
        }
        let cursor = cursor.unwrap_or_else(|| text.encode_utf16().count());
        self.marked = Some(text.to_owned());
        vec![ToProducer::Compose {
            cursor: u32::try_from(cursor).unwrap_or(0),
            text: TextValue::new(text),
        }]
    }

    /// Types `text` in the composition's place; empty only ends it.
    pub(crate) fn commit(&mut self, text: &str) -> Vec<ToProducer> {
        if text.is_empty() {
            return self.cancel();
        }
        self.marked = None;
        text_chunks(text)
            .into_iter()
            .map(|text| ToProducer::Commit { text })
            .collect()
    }

    /// Types what was composed (the input method let go of it).
    pub(crate) fn unmark(&mut self) -> Vec<ToProducer> {
        match self.marked.take() {
            Some(text) => self.commit(&text),
            None => Vec::new(),
        }
    }

    /// The producer stopped taking text: it ended the composition itself.
    pub(crate) fn forget(&mut self) {
        self.marked = None;
    }

    fn cancel(&mut self) -> Vec<ToProducer> {
        match self.marked.take() {
            Some(_) => vec![ToProducer::Compose {
                cursor: 0,
                text: TextValue::new(""),
            }],
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compose(cursor: u32, text: &str) -> ToProducer {
        ToProducer::Compose {
            cursor,
            text: TextValue::new(text),
        }
    }

    fn commit(text: &str) -> ToProducer {
        ToProducer::Commit {
            text: TextValue::new(text),
        }
    }

    #[test]
    fn a_dead_key_composes_then_its_letter_types() {
        let mut c = Composition::default();
        assert_eq!(c.compose("´", None), vec![compose(1, "´")]);
        assert!(c.is_composing());
        assert_eq!(c.len_utf16(), 1);
        assert_eq!(c.commit("é"), vec![commit("é")]);
        assert!(!c.is_composing());
    }

    #[test]
    fn an_ime_moves_its_caret_and_ends_without_typing() {
        let mut c = Composition::default();
        assert_eq!(c.compose("にほん", Some(2)), vec![compose(2, "にほん")]);
        assert_eq!(c.compose("", None), vec![compose(0, "")]);
        // Nothing to end twice.
        assert_eq!(c.compose("", None), vec![]);
        assert_eq!(c.commit(""), vec![]);
    }

    #[test]
    fn unmarking_types_the_composition() {
        let mut c = Composition::default();
        assert_eq!(c.unmark(), vec![]);
        c.compose("日本", None);
        assert_eq!(c.unmark(), vec![commit("日本")]);
        assert!(!c.is_composing());
    }

    #[test]
    fn a_long_commit_goes_in_pieces_and_forgetting_needs_no_message() {
        let mut c = Composition::default();
        assert_eq!(c.commit(&"a".repeat(60)).len(), 2);
        c.compose("x", None);
        c.forget();
        assert_eq!(c.compose("", None), vec![]);
    }
}
