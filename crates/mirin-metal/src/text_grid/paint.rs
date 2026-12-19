//! A grid painted into its box: backgrounds, then shapes and glyphs, then
//! the lines under and through them.
//!
//! Cells meet on whole device pixels: a column's edge is rounded, and what
//! fills its cell goes from edge to edge, so neither two backgrounds nor two
//! box-drawing lines leave a seam where a cell is a fraction of a pixel. A
//! glyph keeps its column's exact place across, as text does, so the letters
//! stay evenly apart.

mod advances;
mod lines;
#[cfg(target_os = "macos")]
mod menlo;

use sumi::{
    font, point, px, Bounds, FontId, FontRun, FontStyle, FontWeight, Pixels, Point, Window,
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
    let mut pen = Pen::new(cell, origin, window);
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
    faces: [Option<FontId>; 4],
    runs: Vec<FontRun>,
    #[cfg(target_os = "macos")]
    menlo: menlo::Menlo,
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
            faces: [Some(mono), None, None, None],
            runs: Vec::new(),
            #[cfg(target_os = "macos")]
            menlo: menlo::Menlo::default(),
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
            self.column(x.saturating_add(width)),
            self.row(line + 1),
        )
    }

    fn glyphs(&mut self, line: usize, row: &Row, window: &mut Window) {
        if row.clusters.is_empty() {
            return;
        }
        resolve(row, &mut self.faces, &mut self.runs, window);
        let text = window.text_system();
        let size = px(self.cell.size);
        #[cfg(target_os = "macos")]
        let template = self.menlo.template(&row.text, size, &self.runs, text);
        #[cfg(target_os = "macos")]
        let substitute = template.is_some();
        let original = || text.layout_grid_line(&row.text, size, &self.runs);
        #[cfg(target_os = "macos")]
        let layout = template.unwrap_or_else(original);
        #[cfg(not(target_os = "macos"))]
        let layout = original();
        let mut advance = advances::widths(&layout);
        let top = f32::from(self.origin.y) + line as f32 * self.cell.height;
        let baseline = window.pixel_snap(px(top + self.baseline));
        // A cluster can cover several ASCII cells. Multiple glyphs for
        // the same cell share its shift and keep their relative positions.
        let mut last: Option<(usize, u32, Pixels)> = None;
        for run in &layout.runs {
            #[cfg(target_os = "macos")]
            let alphabet = substitute
                .then(|| self.menlo.alphabet(run.font_id))
                .flatten();
            for glyph in &run.glyphs {
                let Some(index) = row.glyph_cluster(glyph.index, last.map(|(i, _, _)| i)) else {
                    continue;
                };
                let cluster = &row.clusters[index];
                let cell = cluster.column(glyph.index);
                let shift = match last {
                    Some((was, x, shift)) if was == index && x == cell => shift,
                    _ => {
                        let mut column = px(cell as f32 * self.cell.width);
                        if cluster.is_centred {
                            let cells = px(cluster.width as f32 * self.cell.width);
                            column += (cells - advance(cluster.start, cluster.end)) / 2.0;
                        }
                        column - glyph.position.x
                    }
                };
                last = Some((index, cell, shift));
                let at = point(
                    self.origin.x + shift + glyph.position.x,
                    baseline + glyph.position.y,
                );
                // A glyph that can't be rasterised is left out, as text does.
                let _ = if glyph.is_emoji {
                    window.paint_emoji(at, run.font_id, glyph.id, layout.font_size)
                } else {
                    let id = glyph.id;
                    #[cfg(target_os = "macos")]
                    let id = alphabet.map_or(id, |bank| bank.lookup(&row.text, glyph.index, id));
                    window.paint_glyph(at, run.font_id, id, layout.font_size, cluster.color)
                };
            }
        }
    }
}

fn resolve(row: &Row, faces: &mut [Option<FontId>; 4], runs: &mut Vec<FontRun>, window: &Window) {
    let text = window.text_system();
    runs.clear();
    for run in &row.fonts {
        let slot = usize::from(run.bold) + 2 * usize::from(run.italic);
        let font_id = *faces[slot].get_or_insert_with(|| {
            let mut face = font(mono_family());
            if run.bold {
                face.weight = FontWeight::BOLD;
            }
            if run.italic {
                face.style = FontStyle::Italic;
            }
            text.resolve_font(&face)
        });
        // Adjacent styles may resolve to the same face on this machine.
        if let Some(last) = runs.last_mut().filter(|last| last.font_id == font_id) {
            last.len += run.len;
        } else {
            runs.push(FontRun {
                len: run.len,
                font_id,
            });
        }
    }
}
