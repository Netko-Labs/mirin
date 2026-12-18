//! A row made ready to paint: one string to shape, and where each of its
//! characters goes.
//!
//! The whole row is shaped at once, in runs of one font: shaping a short
//! text costs nearly what a long one does, and a row of forty spans would
//! pay it forty times. Nothing of the shaped line's own widths is used but a
//! cluster's, to centre it: a glyph goes to the column its character is in,
//! so a fallback font's advance or a ligature never moves what follows.

use sumi::{rgba, Hsla};

use super::shapes::is_shape;
use super::{GridSpan, Underline};
use crate::tree::parse_color;

/// One character, or one cluster, and the columns it is drawn in.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Cluster {
    /// Its bytes in the row's text.
    pub start: usize,
    pub end: usize,
    pub x: u32,
    pub width: u32,
    /// Centred in its columns, not set from the first.
    pub is_centred: bool,
    pub color: Hsla,
}

/// The same box-drawing or block character in columns beside each other.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShapeRun {
    pub character: char,
    pub x: u32,
    pub count: u32,
    pub color: Hsla,
}

/// A background, or a line under or through a span.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Stretch<Kind> {
    pub x: u32,
    pub width: u32,
    pub color: Hsla,
    pub kind: Kind,
}

/// A line drawn along a span.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Rule {
    Under(Underline),
    Through,
}

/// A run of the row's text in one font.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FontRun {
    pub len: usize,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Row {
    pub text: String,
    pub fonts: Vec<FontRun>,
    pub clusters: Vec<Cluster>,
    pub shapes: Vec<ShapeRun>,
    pub fills: Vec<Stretch<()>>,
    pub rules: Vec<Stretch<Rule>>,
}

impl Row {
    pub(super) fn new(spans: &[GridSpan], color: u32) -> Self {
        // Reserve from received text, never from an untrusted column count.
        let bytes = spans.iter().map(|span| span.text.len()).sum();
        let mut row = Row {
            text: String::with_capacity(bytes),
            clusters: Vec::with_capacity(bytes.min(512)),
            ..Row::default()
        };
        for span in spans {
            row.add(span, color);
        }
        row
    }

    fn add(&mut self, span: &GridSpan, color: u32) {
        let parsed = |value: &Option<String>| value.as_deref().and_then(parse_color);
        let tinted = |color: u32| {
            let color: Hsla = rgba(color).into();
            color.opacity(span.opacity.unwrap_or(1.0))
        };
        let color = parsed(&span.color).unwrap_or(color);
        let stretch = |color, kind| Stretch {
            x: span.x,
            width: span.width,
            color,
            kind,
        };
        if let Some(background) = parsed(&span.background) {
            let fill = rgba(background).into();
            match self.fills.last_mut() {
                Some(last)
                    if last.color == fill && last.x.checked_add(last.width) == Some(span.x) =>
                {
                    last.width = last.width.saturating_add(span.width);
                }
                _ => self.fills.push(Stretch {
                    x: span.x,
                    width: span.width,
                    color: fill,
                    kind: (),
                }),
            }
        }
        if let Some(underline) = span.underline {
            let color = tinted(parsed(&span.underline_color).unwrap_or(color));
            self.rules.push(stretch(color, Rule::Under(underline)));
        }
        if span.line_through {
            self.rules.push(stretch(tinted(color), Rule::Through));
        }
        self.add_text(span, tinted(color));
    }

    fn add_text(&mut self, span: &GridSpan, color: Hsla) {
        let start = self.text.len();
        let one_wide =
            span.width == 2 && !span.text.is_ascii() && sumi::is_single_grapheme(&span.text);
        if !one_wide && span.text.chars().count() == span.width as usize {
            for (character, x) in span.text.chars().zip(span.x..=u32::MAX) {
                if is_shape(character) {
                    self.add_shape(character, x, color);
                } else if !character.is_whitespace() && !character.is_control() {
                    self.add_cluster([character], x, 1, false, color);
                    continue;
                }
                // It keeps the characters around it apart when they are shaped.
                self.text.push(' ');
            }
        } else if !span.text.trim().is_empty() {
            let characters = span.text.chars().filter(|c| !c.is_control());
            self.add_cluster(characters, span.x, span.width, true, color);
        }
        self.add_font(self.text.len() - start, span);
    }

    fn add_cluster(
        &mut self,
        characters: impl IntoIterator<Item = char>,
        x: u32,
        width: u32,
        is_centred: bool,
        color: Hsla,
    ) {
        let start = self.text.len();
        self.text.extend(characters);
        self.clusters.push(Cluster {
            start,
            end: self.text.len(),
            x,
            width,
            is_centred,
            color,
        });
    }

    fn add_shape(&mut self, character: char, x: u32, color: Hsla) {
        match self.shapes.last_mut() {
            Some(last)
                if last.character == character
                    && last.color == color
                    && last.x.checked_add(last.count) == Some(x) =>
            {
                last.count += 1;
            }
            _ => self.shapes.push(ShapeRun {
                character,
                x,
                count: 1,
                color,
            }),
        }
    }

    fn add_font(&mut self, len: usize, span: &GridSpan) {
        if len == 0 {
            return;
        }
        let (bold, italic) = (span.bold, span.italic);
        match self.fonts.last_mut() {
            Some(last) if last.bold == bold && last.italic == italic => last.len += len,
            _ => self.fonts.push(FontRun { len, bold, italic }),
        }
    }

    /// Most glyphs continue at the next cluster, some share the previous
    /// cluster. A fallback face, a space or a reordered run can skip either.
    pub(super) fn glyph_cluster(&self, byte: usize, last: Option<usize>) -> Option<usize> {
        let next = last.map_or(0, |index| index + 1);
        let covers = |index: usize| {
            self.clusters
                .get(index)
                .is_some_and(|cluster| cluster.start <= byte && byte < cluster.end)
        };
        if covers(next) {
            return Some(next);
        }
        if last.is_some_and(covers) {
            return last;
        }
        self.cluster_at(byte)
    }

    /// The cluster the byte at `index` is in.
    pub(super) fn cluster_at(&self, index: usize) -> Option<usize> {
        let after = self
            .clusters
            .partition_point(|cluster| cluster.start <= index);
        let found = after.checked_sub(1)?;
        (index < self.clusters[found].end).then_some(found)
    }
}

#[cfg(test)]
mod tests;
