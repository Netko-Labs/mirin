use std::sync::Arc;

use super::{Reader, DEEPEST};
use crate::tree::{parse_tree, NodeSpec};

const CARD: &str = r##"{"type":"view","props":{"width":44,"onPress":true,"id":"5","access":{"label":"\"id\":\"7\""},"background":"#18181b"},"children":[{"type":"text","props":{"size":9,"id":"6","color":"#a1a1aa"},"children":["#31"]},{"type":"view","props":{"width":6,"id":"7"},"children":[]},{"type":"text","props":{"id":"8"},"children":["Record \u754c ","\"22\""]},{"type":"svg","props":{"id":"9","markup":"<svg id=\"a\"/>"}},{"type":"input","props":{"id":"10","value":"]}"}}]}"##;

fn read(json: &str) -> Option<NodeSpec> {
    let mut reader = Reader::new(json);
    reader.node().filter(|_| reader.is_done())
}

fn serde(json: &str) -> Option<NodeSpec> {
    serde_json::from_str(json).ok()
}

#[test]
fn a_compact_tree_reads_as_serde_reads_it() {
    for json in [
        CARD.to_owned(),
        CARD.replace(r#""id":"5""#, r#""id":"a longer id than most""#),
        CARD.replace(r#""id":"5","#, ""),
        CARD.replace("#31", ""),
        CARD.replace("#31", &"words ".repeat(20)),
    ] {
        let tree = read(&json).expect("compact");
        assert_eq!(Some(&tree), serde(&json).as_ref(), "{json}");
        // Now that its looks are known.
        for _ in 0..2 {
            assert_eq!(read(&json).as_ref(), Some(&tree), "{json}");
        }
    }
}

#[test]
fn no_change_of_a_byte_reads_as_another_tree() {
    assert!(read(CARD).is_some());
    let _known = [read(CARD), read(CARD)];
    for (at, ch) in CARD.char_indices() {
        assert_eq!(read(&CARD[..at]), None);
        for with in ["", "\"", ",", "}", "]", "\\", "\0", " ", "9", "id"] {
            let mut json = CARD.to_owned();
            json.replace_range(at..at + ch.len_utf8(), with);
            if let Some(tree) = read(&json) {
                assert_eq!(Some(tree), serde(&json), "{json}");
            }
            assert_eq!(parse_tree(&json).ok(), serde(&json), "{json}");
        }
    }
}

#[test]
fn an_id_written_another_way_is_left_to_serde() {
    for id in [
        r#""\u0069d":"5""#,
        r#""id":"\u0035""#,
        r#""id": "5""#,
        r#""id":null"#,
        r#""id":"5","id":"5""#,
        r#""id":5"#,
        "\"id\":\"\t\"",
    ] {
        let json = CARD.replace(r#""id":"5""#, id);
        assert_eq!(parse_tree(&json).ok(), serde(&json), "{json}");
        assert_eq!(parse_tree(&json).ok(), serde(&json), "again {json}");
    }
}

#[test]
fn nodes_that_look_the_same_share_their_props() {
    let looks = |json: &str| match read(json) {
        Some(NodeSpec::View { props, .. }) => props,
        _ => panic!("a view"),
    };
    looks(CARD);
    let first = looks(CARD);
    let other = looks(&CARD.replace(r#""id":"5""#, r#""id":"1234""#));
    assert_eq!(other.id.as_deref(), Some("1234"));
    assert!(Arc::ptr_eq(first.props(), other.props()));
    let wider = looks(&CARD.replace("44", "45"));
    assert_eq!(wider.width, Some(45.0));
    assert_eq!(first.width, Some(44.0));
}

#[test]
fn any_number_of_looks_can_come() {
    let bar = |width: usize| {
        format!(r#"{{"type":"view","props":{{"width":{width},"id":"{width}"}},"children":[]}}"#)
    };
    for width in (0..2_000).flat_map(|width| [width, width, width, width / 2]) {
        assert_eq!(read(&bar(width)), serde(&bar(width)));
    }
}

#[test]
fn a_deep_tree_is_refused_where_serde_refuses_it() {
    let mut json = r#"{"type":"view","props":{"id":"0"},"children":[]}"#.to_owned();
    for depth in 1..=70 {
        json = format!(r#"{{"type":"view","props":{{"id":"{depth}"}},"children":[{json}]}}"#);
        assert_eq!(read(&json).is_some(), depth <= DEEPEST, "{depth}");
        assert_eq!(parse_tree(&json).ok(), serde(&json), "{depth}");
    }
}
