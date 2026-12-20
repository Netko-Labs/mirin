//! One complete grid in the field order emitted by serializeTextGrid.
//! Serde reads the header and any row with escapes or more complex spans.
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

    // JSON's unescaped string form only. A special byte hands the
    // complete row back to Serde. UTF-8 was checked when reading the line.
    // Keep the three field prefixes constant inside the span loop.
    #[inline(always)]
    fn string(&mut self, prefix: &str) -> Option<String> {
        self.take(prefix)?;
        self.take("\"")?;
        for (index, &byte) in self.0.as_bytes().iter().enumerate() {
            match byte {
                b'"' => {
                    let value = self.0[..index].to_owned();
                    self.0 = &self.0[index + 1..];
                    return Some(value);
                }
                0..=31 | b'\\' => return None,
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
        self.take("}")?;
        Some(span)
    }

    fn simple_line(&mut self, hint: usize) -> Option<Vec<GridSpan>> {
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
        // Keep the row boundary until every span has parsed. A quoted string
        // or an underline late in the grid should only retry its own row.
        let mut row = Fields(fields.0);
        let line = if let Some(line) = row.simple_line(hint) {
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
    fields.take("}")?;
    Some((props, fields.0))
}

#[cfg(test)]
mod tests {
    use super::props as parse;
    use crate::patch::ops::{general, grid_sets, parse_patch};
    use crate::text_grid::TextGridProps;

    const PROPS: &str = r##"{"id":"9","columns":80,"cellWidth":8.5,"cellHeight":18,"lines":[[{"x":0,"width":4,"text":"abc "},{"x":4,"width":2,"text":"界","color":"#def","background":"#123456","bold":true,"italic":true}]],"size":13,"color":"#eee"}"##;

    fn patch(props: &str) -> String {
        let set = |p: &str| {
            format!(r#"{{"op":"set","id":"9","node":{{"type":"textgrid","props":{p}}}}}"#)
        };
        format!(r#"{{"patch":[{},{}]}}"#, set(PROPS), set(props))
    }

    #[test]
    fn a_complete_grid_matches_serde_including_the_exact_end_of_the_object() {
        for props in [
            PROPS.to_owned(),
            PROPS.replace("abc ", "🦀💻"),
            PROPS.replace("abc ", "}}],{"),
            PROPS.replace("8.5", "1.25e1"),
            PROPS.replace(r#""x":4"#, r#""x":4294967295"#),
        ] {
            let input = format!("{props}}},");
            let (value, rest) = parse(&input, usize::MAX).unwrap();
            assert_eq!(
                value,
                serde_json::from_str::<TextGridProps>(&props).unwrap()
            );
            assert_eq!(rest, "},");
            let line = patch(&props);
            assert_eq!(grid_sets(&line).unwrap(), general(&line).unwrap());
        }
    }

    #[test]
    fn exceptional_rows_stay_inside_the_grid_decoder() {
        for other in [
            PROPS.replace("abc ", r#"\\\n\"}\u00e9"#),
            PROPS.replace("abc ", r#"\ud83d\ude00"#),
            PROPS.replace("]],", "],[]],"),
            PROPS.replace(r#""italic":true"#, r#""opacity":0.75"#),
            PROPS.replace(r#""bold":true"#, r#""bold":false"#),
            PROPS.replace(r#""x":0,"width":4"#, r#""width":4,"x":0"#),
        ] {
            assert_eq!(
                parse(&other, 4).unwrap(),
                (serde_json::from_str(&other).unwrap(), "")
            );
            let line = patch(&other);
            assert_eq!(parse_patch(&line).unwrap(), general(&line).unwrap());
        }
    }

    #[test]
    fn blank_simple_and_styled_rows_can_share_one_set() {
        let mixed = PROPS.replace("]],", r#"],[],[{"x":3,"width":2,"text":"\"],[]","underline":"curly"}],[{"x":0,"width":2,"text":"界"}],[]],"#);
        for props in [mixed.clone(), PROPS.replace("[[{", "[[],[{")] {
            let (parsed, tail) = parse(&props, 2).unwrap();
            assert_eq!(tail, "");
            assert_eq!(parsed, serde_json::from_str(&props).unwrap());
            assert_eq!(
                grid_sets(&patch(&props)).unwrap(),
                general(&patch(&props)).unwrap()
            );
        }
        for bad in [
            mixed.replace("curly", "invalid"),
            mixed.replace("curly\"", "curly\",\"underline\":\"double\""),
            mixed.replace("],[],", "],,"),
            mixed.replace("],[]],", "],[],],"),
            mixed.replace("],[]],", "],[{\"unknown\":0}]],"),
        ] {
            let input = patch(&bad);
            assert!(parse(&bad, 0).is_none(), "{bad}");
            assert!(parse_patch(&input).is_err(), "{bad}");
            assert!(general(&input).is_err(), "{bad}");
        }
    }

    #[test]
    fn compact_columns_are_unsigned_json_integers_followed_by_a_comma() {
        use super::Fields;

        for n in (0..=999).chain([1_000_000_000, u32::MAX - 1, u32::MAX]) {
            let input = format!("x:{n},next");
            let mut fields = Fields(&input);
            assert_eq!(fields.column("x:"), Some(n));
            assert_eq!(fields.0, ",next");
        }
        for input in ["0", ",", "00,", "01,", "4294967296,", "99999999999,"] {
            assert_eq!(Fields(input).column(""), None, "{input}");
        }
    }

    #[test]
    fn a_bad_last_span_rejects_the_whole_patch() {
        for bad in [
            "+1",
            "01",
            "00",
            "1.0",
            "1e0",
            "-1",
            "",
            "4294967296",
            "10000000000",
        ] {
            let props = PROPS.replace(r#""x":4"#, &format!(r#""x":{bad}"#));
            assert!(parse(&props, 0).is_none());
            assert!(parse_patch(&patch(&props)).is_err(), "{bad}");
        }
        for props in [
            PROPS.replace("界", "\u{1f}"),
            PROPS.replace("界", "\0"),
            PROPS.replace("界", r#"\uDEAD"#),
            PROPS.replace("界", r#"\z"#),
            PROPS.replace(r#""italic":true"#, r#""bold":false"#),
            PROPS.replace(r#""italic":true"#, r#""unknown":true"#),
            PROPS.replace("]],", ",]],"),
            PROPS.replace("true", "true0"),
        ] {
            assert!(parse(&props, 0).is_none());
            assert!(parse_patch(&patch(&props)).is_err(), "{props}");
        }
    }

    #[test]
    fn no_truncation_or_delimiter_edit_bypasses_serde() {
        let props = PROPS.replace("]],", r#"],[],[{"text":"quoted \\"}]],"#);
        for (i, ch) in props.char_indices() {
            assert!(parse(&props[..i], 0).is_none());
            for replacement in ["", ",", "]", "}", "\"", "\\", "+", "0", "\t", "\0"] {
                let mut changed = props.clone();
                changed.replace_range(i..i + ch.len_utf8(), replacement);
                if let Some((parsed, tail)) = parse(&changed, 3) {
                    let value = &changed[..changed.len() - tail.len()];
                    assert_eq!(
                        parsed,
                        serde_json::from_str::<TextGridProps>(value).unwrap(),
                        "{changed}"
                    );
                }
            }
        }
    }
}
