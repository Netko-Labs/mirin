//! mirin: an unsupported character can start a search of every installed
//! face. Reuse short, uniformly styled words when adjacent text changes.
//! Cosmic Text still chooses the fallback fonts and shapes each word.

use collections::HashMap;
use cosmic_text::{AttrsList, AttrsOwned, FontSystem, ShapeLine, ShapeSpan, ShapeWord, Shaping};
use unicode_bidi::{BidiInfo, Level};

#[cfg(test)]
mod tests;

const MAX_LINE_BYTES: usize = 512;
const MAX_WORDS: usize = 128;
const MAX_WORD_BYTES: usize = 32;

#[derive(Default)]
pub(super) struct Words {
    face: Option<AttrsOwned>,
    words: HashMap<String, ShapeWord>,
}

impl Words {
    pub(super) fn shape(
        &mut self,
        fonts: &mut FontSystem,
        text: &str,
        attrs: &AttrsList,
    ) -> Option<ShapeLine> {
        // Keep tabs, paragraph layout, mixed styles and bidi reordering
        // on the full path. Sumi draws decorations outside the shaper.
        if text.len() > MAX_LINE_BYTES || text.is_ascii() || text.chars().any(char::is_control) {
            return None;
        }
        let mut spans = attrs.spans_iter();
        let (range, face) = spans.next()?;
        if spans.next().is_some() || range.start != 0 || range.end != text.len() {
            return None;
        }
        let bidi = BidiInfo::new(text, None);
        if bidi.paragraphs.len() != 1 || bidi.levels.iter().any(|level| *level != Level::ltr()) {
            return None;
        }
        if self.face.as_ref() != Some(face) {
            self.words.clear();
            self.face = Some(face.clone());
        }
        let mut words = Vec::new();
        let mut start = 0;
        // Use the same breaks as ShapeSpan. Each trailing whitespace
        // character is a separate blank word, including repeated spaces.
        for (end, _) in unicode_linebreak::linebreaks(text) {
            // Cosmic Text can join punctuation across a break for a
            // coding ligature. Defer to its font-specific probe.
            if end > 0
                && end < text.len()
                && text.as_bytes()[end - 1].is_ascii_punctuation()
                && text.as_bytes()[end].is_ascii_punctuation()
            {
                return None;
            }
            let word = text[start..end].trim_end();
            if !word.is_empty() {
                words.push(self.word(fonts, attrs, word, start, false));
            }
            start += word.len();
            for space in text[start..end].chars() {
                let next = start + space.len_utf8();
                words.push(self.word(fonts, attrs, &text[start..next], start, true));
                start = next;
            }
        }
        // Preserve the shaper's metrics and ellipsis settings. The line
        // has one left-to-right span and no tab stops to recalculate.
        let mut line = ShapeLine::new(fonts, "", attrs, Shaping::Advanced, 4);
        line.spans.push(ShapeSpan {
            level: Level::ltr(),
            words,
            decoration_spans: Vec::new(),
        });
        Some(line)
    }

    fn word(
        &mut self,
        fonts: &mut FontSystem,
        attrs: &AttrsList,
        text: &str,
        offset: usize,
        blank: bool,
    ) -> ShapeWord {
        // Store byte indices relative to the word. One style covers the
        // entire line, including byte zero, so the same attrs apply here.
        let mut shape = || {
            ShapeWord::new(
                fonts,
                text,
                attrs,
                0..text.len(),
                Level::ltr(),
                blank,
                Shaping::Advanced,
            )
        };
        let mut word = if text.len() > MAX_WORD_BYTES || (!blank && text.is_ascii()) {
            shape()
        } else if let Some(stored) = self.words.get(text) {
            stored.clone()
        } else {
            if self.words.len() == MAX_WORDS {
                self.words.clear();
            }
            let word = shape();
            self.words.insert(text.to_owned(), word.clone());
            word
        };
        for glyph in &mut word.glyphs {
            glyph.start += offset;
            glyph.end += offset;
        }
        word
    }
}
