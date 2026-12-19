//! The patch wire format: `{"patch":[op, …]}`, ops applied in order.

mod grid;
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod grid_replay;

use serde::Deserialize;

use crate::tree::NodeSpec;

/// One change to the retained tree. Nodes are named by their id
/// (`NodeSpec::key`); `before` names the sibling a node goes in front of,
/// none for the end.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum PatchOp {
    /// A new subtree under the view `parent`. Every id in it must be new.
    Insert {
        parent: String,
        #[serde(default)]
        before: Option<String>,
        node: Box<NodeSpec>,
    },
    /// A node already in the tree goes under the view `parent` with its
    /// subtree (a keyed reorder; React never moves a node to another
    /// parent, but the host allows it).
    Move {
        id: String,
        parent: String,
        #[serde(default)]
        before: Option<String>,
    },
    /// A node and its subtree leave the tree.
    Remove { id: String },
    /// A node's own props (and a text node's text) change; a view keeps its
    /// children, so `node` has none. Its type and id stay what they were.
    Set { id: String, node: Box<NodeSpec> },
}

/// Parse a `{"patch":[…]}` line strictly: unknown ops and fields are refused.
pub fn parse_patch(line: &str) -> Result<Vec<PatchOp>, serde_json::Error> {
    if let Some(ops) = grid_sets(line) {
        return Ok(ops);
    }
    general(line)
}

fn general(line: &str) -> Result<Vec<PatchOp>, serde_json::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PatchLine {
        patch: Vec<PatchOp>,
    }
    serde_json::from_str::<PatchLine>(line).map(|line| line.patch)
}

/// The renderer often sends a whole screen of textgrid sets. Both tagged
/// enums buffer a generic copy of the nested spans before deserializing them.
/// Recognize only the exact envelope emitted by TreeSync, including its
/// numeric IDs. A simple row has a fixed field sequence. All other props
/// go through Serde. A mixed commit or error retries the entire patch.
fn grid_sets(line: &str) -> Option<Vec<PatchOp>> {
    let mut rest = line.strip_prefix(r#"{"patch":["#)?;
    let mut sets = Vec::new();
    let mut last_length = 0;
    loop {
        rest = rest.strip_prefix(r#"{"op":"set","id":""#)?;
        let (id, tail) = rest.split_once('"')?;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        rest = tail.strip_prefix(r#","node":{"type":"textgrid","props":"#)?;
        if !rest.starts_with('{') {
            return None;
        }
        let (props, tail) = match grid::row(rest, last_length) {
            Some(row) => row,
            None => {
                let mut stream = serde_json::Deserializer::from_str(rest)
                    .into_iter::<crate::tree::TextGridProps>();
                (stream.next()?.ok()?, rest.get(stream.byte_offset()..)?)
            }
        };
        last_length = props.lines.first().map_or(0, Vec::len);
        let node = NodeSpec::TextGrid { props };
        rest = tail.strip_prefix("}}")?;
        sets.push(PatchOp::Set {
            id: id.to_owned(),
            node: Box::new(node),
        });
        if rest == "]}" {
            return Some(sets);
        }
        rest = rest.strip_prefix(',')?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(id: &str) -> String {
        let props = r##"{"id":"1","columns":4,"cellHeight":18.5,"size":13,"lines":[[{"x":0,"width":2,"text":"界","color":"#a0c123","bold":true},{"x":2,"width":2,"text":"\"}}]},\n\\"}]]}"##;
        format!(r#"{{"op":"set","id":"{id}","node":{{"type":"textgrid","props":{props}}}}}"#)
    }

    #[test]
    fn screen_sets_match_tagged_deserialization() {
        let one = set("1");
        let two = set("202");
        for ops in [one.clone(), format!("{one},{two}")] {
            let input = format!(r#"{{"patch":[{ops}]}}"#);
            assert_eq!(grid_sets(&input).unwrap(), general(&input).unwrap());
        }
    }

    #[test]
    fn mixed_or_differently_written_patches_take_the_regular_path() {
        let first = set("1");
        let last = r#"{"op":"remove","id":"z"}"#;
        let inputs = [
            format!("{first},{last}"),
            set("r1"),
            set(r#"a\"b"#),
            format!(" {first} "),
        ];
        for ops in inputs {
            let input = format!(r#"{{"patch":[{ops}]}}"#);
            assert!(grid_sets(&input).is_none());
            assert_eq!(parse_patch(&input).unwrap(), general(&input).unwrap());
        }
    }

    #[test]
    fn a_bad_field_or_tail_never_returns_a_partial_screen() {
        let first = set("1");
        let second = set("2");
        let line = format!(r#"{{"patch":[{first},{second}]}}"#);
        for broken in [
            line.replace("columns", "unknown"),
            line.replace("columns", r#"columns":3,"columns"#),
            line.replace("width", "bad"),
            line.replace("true", "1"),
            line.replace("0,\"width", "-1,\"width"),
            line.replace("界", r"\udc00"),
            line.replace(r#""2","node""#, r#""2","bad":0,"node""#),
            line.replace(r#""2","node""#, r#""2","id":"3","node""#),
            line.replace(r#""2","node""#, r#""2","op":"set","node""#),
            format!("{line}x"),
            format!(r#"{{"patch":[{first},]}}"#),
            format!(r#"{{"patch":[{first}],"bad":true}}"#),
            line[..line.len() - 1].to_owned(),
        ] {
            assert!(general(&broken).is_err(), "{broken}");
            assert!(parse_patch(&broken).is_err(), "{broken}");
        }
    }

    #[test]
    #[ignore = "opt-in parser measurement in release mode"]
    fn grid_parse_time() {
        use std::{hint::black_box, time::Instant};

        let row = (0..28)
            .map(|i| {
                format!(
                    r##"{{"x":{},"width":6,"text":"│{i:04x} ","color":"#abc123"}}"##,
                    6 * i
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let rows = (1..=43)
            .map(|id| format!(r#"{{"op":"set","id":"{id}","node":{{"type":"textgrid","props":{{"id":"{id}","columns":172,"cellWidth":8,"cellHeight":18,"lines":[[{row}]],"size":13}}}}}}"#))
            .collect::<Vec<_>>().join(",");
        let input = format!(r#"{{"patch":[{rows}]}}"#);
        assert_eq!(grid_sets(&input).unwrap(), general(&input).unwrap());
        let mut timings = [Vec::new(), Vec::new()];
        for iteration in 0..220 {
            for i in [iteration % 2, 1 - iteration % 2] {
                let start = Instant::now();
                let parsed = if i == 0 {
                    general(&input)
                } else {
                    parse_patch(&input)
                };
                drop(black_box(parsed.unwrap()));
                if iteration >= 20 {
                    timings[i].push(start.elapsed().as_nanos());
                }
            }
        }
        for (name, mut ns) in ["general", "direct"].into_iter().zip(timings) {
            ns.sort_unstable();
            eprintln!(
                "{name} {} bytes, p50 {} µs, p95 {} µs",
                input.len(),
                ns[99] / 1000,
                ns[189] / 1000
            );
        }
    }
}
