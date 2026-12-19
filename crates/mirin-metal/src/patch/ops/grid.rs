//! One complete row in the field order emitted by serializeTextGrid.
//! Recognize only simple spans with unsigned columns and unescaped strings.
//! Serde reads the header and any row outside that subset in full. No part
//! of a row is published before its enclosing patch is valid.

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
        let mut stream = serde_json::Deserializer::from_str(self.0).into_iter::<T>();
        let value = stream.next()?.ok()?;
        self.0 = self.0.get(stream.byte_offset()..)?;
        Some(value)
    }

    // JSON's unescaped string form only. A special byte hands the
    // complete row back to Serde. UTF-8 was checked when reading the line.
    #[inline]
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
        // Ten digits fit in u64. Require a comma and check the range
        // before advancing. JSON disallows an empty field and leading zeros.
        let mut value = 0_u64;
        for (index, byte) in self.0.bytes().take(11).enumerate() {
            match byte {
                b'0'..=b'9' => value = value * 10 + u64::from(byte - b'0'),
                b',' if index > 0 && (index == 1 || !self.0.starts_with('0')) => {
                    let column = u32::try_from(value).ok()?;
                    self.0 = &self.0[index..];
                    return Some(column);
                }
                _ => return None,
            }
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
}

pub(super) fn row(input: &str, last_length: usize) -> Option<(TextGridProps, &str)> {
    let mut fields = Fields(input);
    let mut props = TextGridProps {
        id: Some(fields.field(r#"{"id":"#)?),
        columns: fields.field(r#","columns":"#)?,
        cell_width: fields.field(r#","cellWidth":"#)?,
        cell_height: fields.field(r#","cellHeight":"#)?,
        ..TextGridProps::default()
    };
    fields.take(r#","lines":[["#)?;
    // Use only the previous verified span count as a sizing hint, never
    // a column count from the wire. The first row starts empty.
    let mut line = Vec::with_capacity(last_length.min(128));
    loop {
        line.push(fields.span()?);
        if fields.take(",").is_none() {
            break;
        }
    }
    props.lines.push(line);
    fields.take("]]")?;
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
    use super::row;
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
    fn a_complete_row_matches_serde_including_the_exact_end_of_the_object() {
        for props in [
            PROPS.to_owned(),
            PROPS.replace("abc ", "🦀💻"),
            PROPS.replace("abc ", "}}],{"),
            PROPS.replace("8.5", "1.25e1"),
            PROPS.replace(r#""x":4"#, r#""x":4294967295"#),
        ] {
            let input = format!("{props}}},");
            let (value, rest) = row(&input, usize::MAX).unwrap();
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
    fn other_valid_props_use_the_complete_decoder() {
        for other in [
            PROPS.replace("abc ", r#"\\\n\"}\u00e9"#),
            PROPS.replace("abc ", r#"\ud83d\ude00"#),
            PROPS.replace("]],", "],[]],"),
            PROPS.replace(r#""italic":true"#, r#""opacity":0.75"#),
            PROPS.replace(r#""bold":true"#, r#""bold":false"#),
            PROPS.replace(r#""x":0,"width":4"#, r#""width":4,"x":0"#),
        ] {
            assert!(row(&other, 4).is_none());
            let line = patch(&other);
            assert_eq!(parse_patch(&line).unwrap(), general(&line).unwrap());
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
            assert!(row(&props, 0).is_none());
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
            assert!(row(&props, 0).is_none());
            assert!(parse_patch(&patch(&props)).is_err(), "{props}");
        }
    }

    #[test]
    fn no_truncation_or_delimiter_edit_bypasses_serde() {
        for (i, ch) in PROPS.char_indices() {
            assert!(row(&PROPS[..i], 0).is_none());
            for replacement in ["", ",", "]", "}", "\"", "\\", "+", "0", "\t", "\0"] {
                let mut changed = PROPS.to_owned();
                changed.replace_range(i..i + ch.len_utf8(), replacement);
                if let Some((parsed, tail)) = row(&changed, 3) {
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
