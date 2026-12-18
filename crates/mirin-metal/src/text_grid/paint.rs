//! A grid painted into its box: backgrounds, then shapes and glyphs, then
//! the lines under and through them.
//!
//! Cells meet on whole device pixels: a column's edge is rounded, and what
//! fills its cell goes from edge to edge, so neither two backgrounds nor two
//! box-drawing lines leave a seam where a cell is a fraction of a pixel. A
//! glyph keeps its column's exact place across, as text does, so the letters
//! stay evenly apart.

mod lines;

use sumi::{
    font, point, px, Bounds, FontStyle, FontWeight, Hsla, LineLayout, Pixels, Point, TextRun,
    Window,
};

use super::row::Row;
use crate::render::mono_family;

/// A cell's size and its text's, in px.
#[derive(Debug, Clone, Copy)]
pub(super) struct Cell {
    pub width: f32,
    pub height: f32,
    pub size: f32,
}

pub(super) fn paint(rows: &[Row], cell: Cell, origin: Point<Pixels>, window: &mut Window) {
    let pen = Pen::new(cell, origin, window);
    window.paint_layer(|window| {
        for (line, row) in rows.iter().enumerate() {
            for fill in &row.fills {
                let bounds = pen.cells(line, fill.x, fill.width);
                window.paint_quad(sumi::fill(bounds, fill.color));
            }
        }
    });
    window.paint_layer(|window| {
        for (line, row) in rows.iter().enumerate() {
            for run in &row.shapes {
                pen.shapes(line, run, window);
            }
            pen.glyphs(line, row, window);
            for rule in &row.rules {
                pen.rule(line, rule, window);
            }
        }
    });
}

/// Where a grid's cells are on the window's device pixels.
struct Pen {
    cell: Cell,
    origin: Point<Pixels>,
    scale: f32,
    /// A light line, in device pixels.
    light: i32,
    /// From a row's top to its text's baseline, and to the two lines a rule draws.
    baseline: f32,
    under: f32,
    through: f32,
}

impl Pen {
    fn new(cell: Cell, origin: Point<Pixels>, window: &Window) -> Self {
        let text = window.text_system();
        let mono = text.resolve_font(&font(mono_family()));
        let height = px(cell.size);
        let ascent = f32::from(text.ascent(mono, height));
        let descent = f32::from(text.descent(mono, height)).abs();
        let x_height = f32::from(text.x_height(mono, height));
        let baseline = (cell.height - ascent - descent) / 2.0 + ascent;
        let scale = window.scale_factor();
        Pen {
            cell,
            origin,
            scale,
            light: ((cell.size * scale / 15.0).round() as i32).max(1),
            baseline,
            under: baseline + descent * 0.5,
            through: baseline - x_height / 2.0,
        }
    }

    /// The device pixel a column's left edge is on.
    fn column(&self, x: u32) -> i32 {
        ((f32::from(self.origin.x) + x as f32 * self.cell.width) * self.scale).round() as i32
    }

    /// The device pixel a row's top edge is on.
    fn row(&self, line: usize) -> i32 {
        ((f32::from(self.origin.y) + line as f32 * self.cell.height) * self.scale).round() as i32
    }

    /// Device pixels, as the window takes them.
    fn bounds(&self, left: i32, top: i32, right: i32, bottom: i32) -> Bounds<Pixels> {
        let at = |pixels: i32| px(pixels as f32 / self.scale);
        Bounds::from_corners(point(at(left), at(top)), point(at(right), at(bottom)))
    }

    fn cells(&self, line: usize, x: u32, width: u32) -> Bounds<Pixels> {
        self.bounds(
            self.column(x),
            self.row(line),
            self.column(x + width),
            self.row(line + 1),
        )
    }

    fn glyphs(&self, line: usize, row: &Row, window: &mut Window) {
        if row.clusters.is_empty() {
            return;
        }
        let layout = shaped(row, self.cell.size, window);
        let top = f32::from(self.origin.y) + line as f32 * self.cell.height;
        let baseline = window.pixel_snap(px(top + self.baseline));
        // The cluster the last glyph was in, and how far the line's own
        // place for it is from its column's.
        let mut last: Option<(usize, Pixels)> = None;
        for run in &layout.runs {
            for glyph in &run.glyphs {
                let Some(index) = row.cluster_at(glyph.index) else {
                    continue;
                };
                let cluster = &row.clusters[index];
                let shift = match last {
                    Some((was, shift)) if was == index => shift,
                    _ => {
                        let mut column = px(cluster.x as f32 * self.cell.width);
                        if cluster.is_centred {
                            let cells = px(cluster.width as f32 * self.cell.width);
                            column += (cells - advance(&layout, cluster.start, cluster.end)) / 2.0;
                        }
                        column - glyph.position.x
                    }
                };
                last = Some((index, shift));
                let at = point(
                    self.origin.x + shift + glyph.position.x,
                    baseline + glyph.position.y,
                );
                // A glyph that can't be rasterised is left out, as text does.
                let _ = if glyph.is_emoji {
                    window.paint_emoji(at, run.font_id, glyph.id, layout.font_size)
                } else {
                    window.paint_glyph(at, run.font_id, glyph.id, layout.font_size, cluster.color)
                };
            }
        }
    }
}

/// How wide the line shaped the text from `start` to `end`.
fn advance(layout: &LineLayout, start: usize, end: usize) -> Pixels {
    (layout.x_for_index(end) - layout.x_for_index(start)).abs()
}

fn shaped(row: &Row, text_size: f32, window: &Window) -> std::sync::Arc<LineLayout> {
    let family = mono_family();
    let runs: Vec<TextRun> = row
        .fonts
        .iter()
        .map(|run| {
            let mut font = font(family.clone());
            if run.bold {
                font.weight = FontWeight::BOLD;
            }
            if run.italic {
                font.style = FontStyle::Italic;
            }
            TextRun {
                len: run.len,
                font,
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }
        })
        .collect();
    window
        .text_system()
        .layout_line(row.text.as_str(), px(text_size), &runs, None)
}
