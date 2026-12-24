//! The patch wire format: `{"patch":[op, …]}`, ops applied in order.

mod grid;
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod grid_replay;
mod kinds;
#[cfg(test)]
mod mixed;

use serde::Deserialize;

use crate::tree::read::Reader;
use crate::tree::{NodeId, NodeSpec};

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
        parent: NodeId,
        #[serde(default)]
        before: Option<NodeId>,
        node: Box<NodeSpec>,
    },
    /// A node already in the tree goes under the view `parent` with its
    /// subtree (a keyed reorder; React never moves a node to another
    /// parent, but the host allows it).
    Move {
        id: NodeId,
        parent: NodeId,
        #[serde(default)]
        before: Option<NodeId>,
    },
    /// A node and its subtree leave the tree.
    Remove { id: NodeId },
    /// A node's own props (and a text node's text) change; a view keeps its
    /// children, so `node` has none. Its type and id stay what they were.
    Set { id: NodeId, node: Box<NodeSpec> },
}

/// Parse a `{"patch":[…]}` line strictly: unknown ops and fields are refused.
pub fn parse_patch(line: &str) -> Result<Vec<PatchOp>, serde_json::Error> {
    if let Some(ops) = compact(line) {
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

/// A patch in the shape the drivers write it (`tree/read.rs`), its grids in
/// the field order of TreeSync. On failure serde has the whole patch, before
/// anything reaches the document.
fn compact(line: &str) -> Option<Vec<PatchOp>> {
    let mut line = Reader::new(line);
    line.take(r#"{"patch":["#)?;
    let mut ops = Vec::new();
    let mut last_length = 0;
    loop {
        ops.push(op(&mut line, &mut last_length)?);
        if line.skip("]}") {
            return line.is_done().then_some(ops);
        }
        line.take(",")?;
    }
}

fn op(line: &mut Reader, last_length: &mut usize) -> Option<PatchOp> {
    let op = if line.skip(r#"{"op":"set","id":"#) {
        let id = id(line)?;
        PatchOp::Set {
            id,
            node: node(line, last_length)?,
        }
    } else if line.skip(r#"{"op":"insert","parent":"#) {
        let parent = id(line)?;
        let before = if line.skip(r#","before":"#) {
            Some(id(line)?)
        } else {
            None
        };
        PatchOp::Insert {
            parent,
            before,
            node: node(line, last_length)?,
        }
    } else if line.starts_with(r#"{"op":"remove""#) || line.starts_with(r#"{"op":"move""#) {
        // They hold no nodes, so serde's limit of 128 levels is not started again inside one.
        return line.value();
    } else {
        return None;
    };
    line.take("}")?;
    Some(op)
}

fn id(line: &mut Reader) -> Option<NodeId> {
    line.string().map(|id| NodeId::from(&*id))
}

fn node(line: &mut Reader, last_length: &mut usize) -> Option<Box<NodeSpec>> {
    line.take(r#","node":"#)?;
    if !line.skip(r#"{"type":"textgrid","props":"#) {
        return line.node().map(Box::new);
    }
    let props = line.read(|text| grid::props(text, *last_length).or_else(|| value(text)))?;
    line.take("}")?;
    *last_length = props.lines.last().map_or(0, Vec::len);
    Some(Box::new(NodeSpec::TextGrid { props }))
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
            assert_eq!(compact(&input).unwrap(), general(&input).unwrap());
        }
    }

    #[test]
    fn a_patch_reads_the_same_with_or_without_a_compact_grid() {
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
        assert_eq!(compact(&input).unwrap(), general(&input).unwrap());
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
