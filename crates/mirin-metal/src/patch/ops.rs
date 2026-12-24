//! The patch wire format: `{"patch":[op, …]}`, ops applied in order.

mod grid;
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod grid_replay;
mod kinds;
#[cfg(test)]
mod mixed;

use serde::Deserialize;

use crate::tree::NodeSpec;

/// One change to the retained tree. Nodes are named by their id
/// (`NodeSpec::key`); `before` names the sibling a node goes in front of,
/// none for the end.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "lowercase",
    deny_unknown_fields,
    remote = "Self"
)]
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

/// The renderer often sends a screen of grids alongside a cursor move.
/// A tagged PatchOp followed by a tagged NodeSpec would buffer every
/// grid span. Read TreeSync's compact grids directly and let Serde
/// decode neighbouring operations. On failure, retry the whole patch
/// before anything reaches the document.
fn grid_sets(line: &str) -> Option<Vec<PatchOp>> {
    let mut rest = line.strip_prefix(r#"{"patch":["#)?;
    let mut ops = Vec::new();
    let mut last_length = None;
    loop {
        let (op, tail) = if let Some((id, body)) = grid_header(rest) {
            let (props, tail) =
                grid::props(body, last_length.unwrap_or(0)).or_else(|| value(body))?;
            last_length = Some(props.lines.last().map_or(0, Vec::len));
            let node = Box::new(NodeSpec::TextGrid { props });
            (
                PatchOp::Set {
                    id: id.to_owned(),
                    node,
                },
                tail.strip_prefix("}}")?,
            )
        } else {
            // Do not deserialize ordinary patches twice. Only search
            // ahead when the first operation is not a compact grid.
            if ops.is_empty() && !rest.contains(GRID_PROPS) {
                return None;
            }
            sibling(rest)?
        };
        ops.push(op);
        if tail == "]}" {
            return last_length.map(|_| ops);
        }
        rest = tail.strip_prefix(',')?;
    }
}

const GRID_PROPS: &str = r#","node":{"type":"textgrid","props":"#;

fn grid_header(input: &str) -> Option<(&str, &str)> {
    let rest = input.strip_prefix(r#"{"op":"set","id":""#)?;
    let (id, tail) = rest.split_once('"')?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let body = tail.strip_prefix(GRID_PROPS)?;
    body.starts_with('{').then_some((id, body))
}

fn sibling(input: &str) -> Option<(PatchOp, &str)> {
    let (op, tail) = value::<PatchOp>(input)?;
    // A cursor can insert a view containing a text leaf. Leave recursive
    // view trees to the full decoder with its usual JSON nesting limit.
    let node = match &op {
        PatchOp::Insert { node, .. } | PatchOp::Set { node, .. } => Some(node.as_ref()),
        PatchOp::Move { .. } | PatchOp::Remove { .. } => None,
    };
    if matches!(node, Some(NodeSpec::View { children, .. })
        if children.iter().any(|child| matches!(child, NodeSpec::View { .. })))
    {
        return None;
    }
    Some((op, tail))
}

#[inline]
fn value<'a, T: Deserialize<'a>>(input: &'a str) -> Option<(T, &'a str)> {
    let mut stream = serde_json::Deserializer::from_str(input).into_iter::<T>();
    let parsed = stream.next()?.ok()?;
    Some((parsed, input.get(stream.byte_offset()..)?))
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
    fn patches_without_a_compact_grid_take_the_regular_path() {
        let first = set("1");
        let last = r#"{"op":"remove","id":"z"}"#;
        let inputs = [
            last.to_owned(),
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
