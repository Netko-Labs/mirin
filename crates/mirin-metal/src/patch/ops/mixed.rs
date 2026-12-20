use super::{general, grid_sets, parse_patch, PatchOp};

const GRID: &str = r#"{"op":"set","id":"2","node":{"type":"textgrid","props":{"id":"2","columns":4,"cellWidth":8,"cellHeight":18,"lines":[[{"x":0,"width":4,"text":"界AB"}]]}}}"#;
const LABEL: &str = r##"{"op":"set","id":"8","node":{"type":"text","props":{"id":"8","color":"#abc123"},"children":["\"}],\\","\u754c"]}}"##;
const CARET: &str = r#"{"op":"set","id":"7","node":{"type":"view","props":{"id":"7","width":8,"height":18,"absolute":true,"top":756,"left":1360}}}"#;
const INSERT: &str = r#"{"op":"insert","parent":"7","node":{"type":"view","props":{"id":"11"},"children":[{"type":"text","children":["│"]}]}}"#;
const MOVE: &str = r#"{"op":"move","id":"8","parent":"7","before":"11"}"#;
const REMOVE: &str = r#"{"op":"remove","id":"3"}"#;

fn patch(ops: &[&str]) -> String {
    format!(r#"{{"patch":[{}]}}"#, ops.join(","))
}

#[test]
fn a_moving_cursor_keeps_the_grid_decoder_in_both_orders() {
    for ops in [
        [LABEL, CARET, GRID, REMOVE],
        [GRID, LABEL, REMOVE, CARET],
        [REMOVE, GRID, CARET, LABEL],
        [GRID, CARET, GRID, LABEL],
        [INSERT, MOVE, GRID, CARET],
        [GRID, INSERT, MOVE, CARET],
    ] {
        let line = patch(&ops);
        let decoded = grid_sets(&line).expect("compact React operations");
        assert_eq!(decoded.len(), ops.len());
        assert_eq!(decoded, general(&line).unwrap());
    }
    let ops = grid_sets(&patch(&[REMOVE, LABEL, GRID, CARET])).unwrap();
    assert!(matches!(&ops[0], PatchOp::Remove {id} if id=="3"));
}

#[test]
fn a_bad_sibling_is_never_dropped_or_partially_applied() {
    for op in [
        INSERT.replace("children", "extra"),
        MOVE.replace("before", "unknown"),
        CARET.replace("width", "unknown"),
        CARET.replace("true", "2"),
        CARET.replace("\"view\"", "\"view\",\"type\":\"text\""),
        LABEL.replace(r#""id":"8","node""#, r#""id":"8","id":"0","node""#),
        LABEL.replace(r#"\u754c"#, r#"\ud800"#),
        LABEL.replace("\"node\":", "\"node\":null,\"node\":"),
        REMOVE.replace("\"3\"", "\"3\",\"extra\":1"),
        REMOVE.replace("\"3\"", "\"3\",\"id\":\"4\""),
        REMOVE.replace("remove", "unknown"),
        format!("{CARET}{LABEL}"),
        format!("{REMOVE},"),
    ] {
        for input in [patch(&[GRID, &op]), patch(&[&op, GRID])] {
            assert!(general(&input).is_err(), "{input}");
            assert!(grid_sets(&input).is_none(), "{input}");
            assert!(parse_patch(&input).is_err(), "{input}");
        }
    }
}

#[test]
fn recursive_views_still_use_the_outer_json_depth_limit() {
    for op in ["insert", "set"] {
        let target = if op == "insert" {
            r#""parent":"1""#
        } else {
            r#""id":"4""#
        };
        let mut view = r#"{"type":"view"}"#.to_owned();
        for depth in 1..=68 {
            view = format!(r#"{{"type":"view","children":[{view}]}}"#);
            let sibling = format!(r#"{{"op":"{op}",{target},"node":{view}}}"#);
            let input = patch(&[GRID, &sibling]);
            assert!(grid_sets(&input).is_none(), "depth {depth}");
            assert_eq!(
                parse_patch(&input).ok(),
                general(&input).ok(),
                "depth {depth}"
            );
        }
    }
}

#[test]
fn changing_mixed_patch_delimiters_never_bypasses_validation() {
    let input = patch(&[MOVE, INSERT, REMOVE, LABEL, GRID, CARET]);
    for (index, ch) in input.char_indices() {
        assert!(grid_sets(&input[..index]).is_none());
        if !matches!(ch, '{' | '}' | '[' | ']' | ':' | ',' | '"' | '\\') {
            continue;
        }
        for replacement in ["", "\"", ",", "}", "]", "\\", "\0"] {
            let mut changed = input.clone();
            changed.replace_range(index..index + ch.len_utf8(), replacement);
            if let Some(ops) = grid_sets(&changed) {
                assert_eq!(ops, general(&changed).unwrap(), "{changed}");
            }
        }
    }
}
