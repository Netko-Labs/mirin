//! Text in fixed cells (`textgrid`): a terminal's screen, a hex dump, a
//! character map, drawn in one paint with no element per span.
//!
//! A terminal row made of views was two views and a text for every span of
//! one look, so a full-screen program was thousands of elements to build,
//! lay out and paint each frame, and its box-drawing lines broke between
//! rows, since a font's glyphs are as tall as the font and not as the cell.
//! Here a node is one box of `columns` by `lines` cells, and a canvas paints
//! it: the backgrounds, then the box-drawing and block characters as shapes
//! that fill their cells (`shapes.rs`), then the glyphs, each put at its
//! column whatever its font's advance (`row.rs`).
//!
//! A span says its column `x`, its `width` in columns, and its look. One
//! character a column is placed a character a column; any other text is one
//! cluster, centred in the span's columns: a wide character, an emoji, a
//! letter with its marks. A host that takes `textgrid` says `"textGrid":true`
//! in its `protocol` line; one from before refuses a tree with it.

mod paint;
mod row;
mod shapes;

use serde::Deserialize;
use sumi::{div, prelude::*, px, AnyElement};

use crate::tree::parse_color;
pub(crate) use paint::Frame;

/// In the host binary while it draws `textgrid` nodes.
pub const TEXT_GRID_MARKER: &str = "MIRIN_METAL_TEXT_GRID";

/// The text's size without `size`, as a text's (`render_text` inherits it).
const DEFAULT_SIZE: f32 = 16.0;

/// Props for a `textgrid` node.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct TextGridProps {
    /// Stable identity, only to address the node in a patch (`patch/`).
    pub id: Option<String>,
    /// Cells across; the node is this wide whatever its spans say.
    pub columns: u32,
    /// One cell's size, in px. A fraction is kept: cells meet on whole
    /// device pixels.
    pub cell_width: f32,
    pub cell_height: f32,
    /// The text's size, in px.
    pub size: Option<f32>,
    /// The colour of a span with none of its own (white without it).
    pub color: Option<String>,
    /// The rows, from the top, each its spans; the node is this many tall.
    pub lines: Vec<Vec<GridSpan>>,
    pub opacity: Option<f32>,
}

/// Cells of one look beside each other in a row.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct GridSpan {
    /// Its first column.
    pub x: u32,
    /// How many columns it covers.
    pub width: u32,
    pub text: String,
    pub color: Option<String>,
    pub background: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub underline: Option<Underline>,
    /// The underline's colour; the text's without it.
    pub underline_color: Option<String>,
    pub line_through: bool,
    /// The text's, its lines' and its shapes', not its background's.
    pub opacity: Option<f32>,
}

/// How a span is underlined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

impl TextGridProps {
    /// What it says, a line a row, for a screen reader.
    pub(crate) fn words(&self) -> String {
        let mut words = String::new();
        for (index, line) in self.lines.iter().enumerate() {
            if index > 0 {
                words.push('\n');
            }
            let mut column = 0;
            for span in line {
                words.extend(std::iter::repeat_n(
                    ' ',
                    span.x.saturating_sub(column).min(self.columns) as usize,
                ));
                words.push_str(&span.text);
                column = span.x.saturating_add(span.width);
            }
            words.truncate(words.trim_end_matches(' ').len());
        }
        words
    }
}

pub(crate) fn render_text_grid(props: &TextGridProps, frame: &mut Frame) -> AnyElement {
    thread_local!(static TRACED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if !TRACED.with(|traced| traced.replace(true)) {
        crate::trace::log(format_args!(
            "{TEXT_GRID_MARKER}: a textgrid node was drawn"
        ));
    }
    let cell = paint::Cell {
        width: props.cell_width.max(0.0),
        height: props.cell_height.max(0.0),
        size: props.size.unwrap_or(DEFAULT_SIZE).max(1.0),
    };
    let color = props.color.as_deref().and_then(parse_color);
    let rows: Vec<row::Row> = props
        .lines
        .iter()
        .map(|line| row::Row::new(line, color.unwrap_or(0xffffffff)))
        .collect();
    let width = px(props.columns as f32 * cell.width);
    let height = px(props.lines.len() as f32 * cell.height);
    let painter = frame.painter();
    let canvas = sumi::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| painter.paint(&rows, cell, bounds.origin, window),
    );
    // A canvas can own its fixed size. Only a grid with opacity needs
    // the div that applies inherited opacity to everything painted inside.
    if let Some(opacity) = props.opacity {
        div()
            .w(width)
            .h(height)
            .flex_shrink_0()
            .opacity(opacity)
            .child(canvas.size_full())
            .into_any_element()
    } else {
        canvas.w(width).h(height).flex_shrink_0().into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{TextGridProps, Underline};
    use crate::tree::{parse_tree, NodeSpec};

    fn grid(props: &str) -> TextGridProps {
        let tree = format!(r#"{{"type":"textgrid","props":{props}}}"#);
        match parse_tree(&tree).expect("the grid parses") {
            NodeSpec::TextGrid { props } => props,
            other => panic!("not a text grid: {other:?}"),
        }
    }

    #[test]
    fn a_span_parses_with_its_look() {
        let grid = grid(
            r##"{"id":"4","columns":80,"cellWidth":8.4,"cellHeight":18,"size":14,
              "lines":[[{"x":2,"width":2,"text":"ok","color":"#fff","background":"#123",
                "bold":true,"underline":"curly","underlineColor":"#f00"}],[]]}"##,
        );
        let span = &grid.lines[0][0];
        assert_eq!((span.x, span.width, span.text.as_str()), (2, 2, "ok"));
        assert_eq!(span.underline, Some(Underline::Curly));
        assert!(span.bold && !span.italic && !span.line_through);
        assert_eq!(grid.lines.len(), 2);
    }

    #[test]
    fn a_screen_reader_hears_its_lines_with_their_gaps() {
        let grid = grid(
            r#"{"columns":20,"cellWidth":8,"cellHeight":16,"lines":[
              [{"x":0,"width":2,"text":"ls"},{"x":4,"width":3,"text":"-la"}],
              [],
              [{"x":1,"width":4,"text":"src "}]]}"#,
        );
        assert_eq!(grid.words(), "ls  -la\n\n src");
    }

    #[test]
    fn an_unknown_prop_is_refused() {
        for props in [
            r#"{"rows":3}"#,
            r#"{"lines":[[{"x":0,"width":1,"text":"a","blink":true}]]}"#,
            r#"{"lines":[[{"x":0,"width":1,"text":"a","underline":"zigzag"}]]}"#,
        ] {
            let tree = format!(r#"{{"type":"textgrid","props":{props}}}"#);
            assert!(parse_tree(&tree).is_err(), "{props}");
        }
    }
}

// Grids drawn by GPUI on its test platform, through the host's `RootView`.
#[cfg(test)]
mod drawn_tests;
