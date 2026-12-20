//! One complete grid in the field order emitted by serializeTextGrid.
//! Serde reads header values, individual escaped strings and decoration
//! values. A row with a different field order can still use the full parser.
//! No part of a grid is published before its enclosing patch is valid.

use crate::text_grid::{GridSpan, TextGridProps};
use serde::Deserialize;

struct Fields<'a>(&'a str);

impl<'a> Fields<'a> {
    #[inline]
    fn take(&mut self, prefix: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(prefix)?;
        Some(())
    }

    #[inline]
    fn field<T: Deserialize<'a>>(&mut self, prefix: &str) -> Option<T> {
        self.take(prefix)?;
        self.value()
    }

    #[inline]
    fn value<T: Deserialize<'a>>(&mut self) -> Option<T> {
        let (value, tail) = super::value(self.0)?;
        self.0 = tail;
        Some(value)
    }

    // UTF-8 was checked when reading the line. On a backslash, restart
    // at this string's opening quote so Serde handles every JSON escape.
    // Keep the three field prefixes constant inside the span loop.
    #[inline(always)]
    fn string(&mut self, prefix: &str) -> Option<String> {
        self.take(prefix)?;
        let quoted = self.0;
        self.take("\"")?;
        for (index, &byte) in self.0.as_bytes().iter().enumerate() {
            match byte {
                b'"' => {
                    let value = self.0[..index].to_owned();
                    self.0 = &self.0[index + 1..];
                    return Some(value);
                }
                b'\\' => {
                    self.0 = quoted;
                    return self.value();
                }
                0..=31 => return None,
                _ => {}
            }
        }
        None
    }

    // Only unsigned JSON integers followed by the next field.
    #[inline]
    fn column(&mut self, prefix: &str) -> Option<u32> {
        self.take(prefix)?;
        // Reject a second digit after zero. Checked arithmetic also
        // bounds the scan, since eleven digits cannot fit in a u32.
        let mut value = 0_u32;
        for (index, byte) in self.0.bytes().enumerate() {
            if byte == b',' && index > 0 {
                self.0 = &self.0[index..];
                return Some(value);
            }
            if !byte.is_ascii_digit() || (index > 0 && value == 0) {
                break;
            }
            value = value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
        }
        None
    }

    #[inline]
    fn span(&mut self) -> Option<GridSpan> {
        let mut span = GridSpan {
            x: self.column(r#"{"x":"#)?,
            width: self.column(r#","width":"#)?,
            text: self.string(r#","text":"#)?,
            ..GridSpan::default()
        };
        if self.0.starts_with(r#","color":"#) {
            span.color = Some(self.string(r#","color":"#)?);
        }
        if self.0.starts_with(r#","background":"#) {
            span.background = Some(self.string(r#","background":"#)?);
        }
        span.bold = self.take(r#","bold":true"#).is_some();
        span.italic = self.take(r#","italic":true"#).is_some();
        if self.0.starts_with(',') {
            self.decorations(&mut span)?;
        }
        self.take("}")?;
        Some(span)
    }

    // Keep less common span fields out of the loop over plain text.
    // Serde owns enum spellings, escaped colours and number syntax.
    fn decorations(&mut self, span: &mut GridSpan) -> Option<()> {
        if self.take(r#","underline":"#).is_some() {
            span.underline = self.value()?;
        }
        if self.take(r#","underlineColor":"#).is_some() {
            span.underline_color = self.value()?;
        }
        span.line_through = self.take(r#","lineThrough":true"#).is_some();
        if self.take(r#","opacity":"#).is_some() {
            span.opacity = self.value()?;
        }
        Some(())
    }

    fn compact_line(&mut self, hint: usize) -> Option<Vec<GridSpan>> {
        self.take("[")?;
        if self.take("]").is_some() {
            return Some(Vec::new());
        }
        // Size from a previously decoded row, never a column count from the wire.
        let mut line = Vec::with_capacity(hint.min(128));
        loop {
            line.push(self.span()?);
            if self.take(",").is_none() {
                break;
            }
        }
        self.take("]")?;
        Some(line)
    }
}

pub(super) fn props(input: &str, last_length: usize) -> Option<(TextGridProps, &str)> {
    let mut fields = Fields(input);
    let mut props = TextGridProps {
        id: Some(fields.field(r#"{"id":"#)?),
        columns: fields.field(r#","columns":"#)?,
        cell_width: fields.field(r#","cellWidth":"#)?,
        cell_height: fields.field(r#","cellHeight":"#)?,
        ..TextGridProps::default()
    };
    fields.take(r#","lines":["#)?;
    let mut hint = last_length;
    loop {
        // Preserve the row boundary until every span has parsed. A
        // different field order should only cost a retry of its own row.
        let mut row = Fields(fields.0);
        let line = if let Some(line) = row.compact_line(hint) {
            fields = row;
            line
        } else {
            fields.value()?
        };
        hint = line.len();
        props.lines.push(line);
        if fields.take(",").is_none() {
            break;
        }
    }
    fields.take("]")?;
    if fields.0.starts_with(r#","size":"#) {
        props.size = Some(fields.field(r#","size":"#)?);
    }
    if fields.0.starts_with(r#","color":"#) {
        props.color = Some(fields.field(r#","color":"#)?);
    }
    if fields.take(r#","opacity":"#).is_some() {
        props.opacity = fields.value()?;
    }
    fields.take("}")?;
    Some((props, fields.0))
}

#[cfg(test)]
mod tests;
