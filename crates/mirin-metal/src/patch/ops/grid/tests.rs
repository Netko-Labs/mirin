use super::{props as parse, Fields};
use crate::patch::ops::{general, grid_sets, parse_patch};
use crate::text_grid::{GridSpan, TextGridProps};

const PROPS: &str = r##"{"id":"9","columns":80,"cellWidth":8.5,"cellHeight":18,"lines":[[{"x":0,"width":4,"text":"abc "},{"x":4,"width":2,"text":"界","color":"#def","background":"#123456","bold":true,"italic":true}]],"size":13,"color":"#eee"}"##;

fn patch(props: &str) -> String {
    let set =
        |p: &str| format!(r#"{{"op":"set","id":"9","node":{{"type":"textgrid","props":{p}}}}}"#);
    format!(r#"{{"patch":[{},{}]}}"#, set(PROPS), set(props))
}

#[test]
fn escaped_text_and_independent_styles_stay_on_the_compact_path() {
    for style in [
        "",
        r#","lineThrough":true"#,
        r#","opacity":0"#,
        r#","opacity":6e-1"#,
        r##","underlineColor":"#eeaa11""##,
        r##","underline":"curly","underlineColor":"#12\u0033","lineThrough":true,"opacity":0.5"##,
    ] {
        for text in [
            r#"\"ok\""#,
            r#"C:\\data\\"#,
            r#"\ud83e\udd80"#,
            r#"\"}},\n\t\u0000"#,
        ] {
            let row = format!(
                r#"[{{"x":0,"width":4,"text":"{text}"{style}}},{{"x":4,"width":1,"text":"x"}}]"#
            );
            let input = format!("{row},[]");
            let mut fields = Fields(&input);
            let value = fields.compact_line(0).expect("compact row");
            assert_eq!(value, serde_json::from_str::<Vec<GridSpan>>(&row).unwrap());
            assert_eq!(fields.0, ",[]");
            let props = format!(
                r#"{{"id":"9","columns":5,"cellWidth":8,"cellHeight":18,"lines":[{row}]}}"#
            );
            let wire = patch(&props);
            assert_eq!(grid_sets(&wire).unwrap(), general(&wire).unwrap());
        }
    }
}

#[test]
fn opacity_at_the_end_of_a_grid_keeps_the_decoded_rows() {
    let alpha = PROPS.replace(r##""#eee"}"##, r##""#eee","opacity":0.75}"##);
    let (value, tail) = parse(&alpha, 0).unwrap();
    assert_eq!(tail, "");
    assert_eq!(value.opacity, Some(0.75));
    assert_eq!(
        grid_sets(&patch(&alpha)).unwrap(),
        general(&patch(&alpha)).unwrap()
    );
}

#[test]
fn a_late_decoration_must_be_complete_and_unique() {
    for bad in [
        r#""underline":"broken""#,
        r#""underline":"double","underline":"curly""#,
        r#""underlineColor":"\uDEAD""#,
        r#""lineThrough":1"#,
        r#""lineThrough":true,"lineThrough":false"#,
        r#""opacity":0.5,"opacity":0.75"#,
        r#""opacity":1e"#,
        r#""opacity":"0.3""#,
        r#""opacity":0.5,"extra":true"#,
    ] {
        let props = PROPS.replace(r#""italic":true"#, bad);
        let line = patch(&props);
        assert!(parse(&props, 0).is_none(), "{bad}");
        assert!(parse_patch(&line).is_err(), "{bad}");
        assert!(general(&line).is_err(), "{bad}");
    }
    for bad in [
        r##""#eee","opacity":0.5,"opacity":0.1}"##,
        r##""#eee","opacity":01}"##,
        r##""#eee","opacity":1e+}"##,
    ] {
        let props = PROPS.replace(r##""#eee"}"##, bad);
        let line = patch(&props);
        assert!(parse(&props, 0).is_none(), "{bad}");
        assert!(parse_patch(&line).is_err(), "{bad}");
        assert!(general(&line).is_err(), "{bad}");
    }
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
fn escapes_and_reordered_fields_stay_inside_the_grid_decoder() {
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
    let style = r##""italic":true,"underline":"dotted","underlineColor":"#e77","lineThrough":true,"opacity":0.3"##;
    let props = PROPS
        .replace(r#""italic":true"#, style)
        .replace("]],", r#"],[],[{"text":"quoted \\"}]],"#)
        .replace(r##""#eee"}"##, r##""#eee","opacity":1.0}"##);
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
