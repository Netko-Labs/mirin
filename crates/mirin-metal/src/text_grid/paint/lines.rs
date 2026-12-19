//! What a grid draws with no glyph: box-drawing and block characters, and
//! the lines under and through its text.

use std::rc::Rc;

use sumi::{
    outline, point, px, size, BorderStyle, Bounds, ContentMask, Hsla, PathBuilder, Pixels,
    UnderlineStyle, Window,
};

use super::Pen;
use crate::text_grid::row::{Rule, ShapeRun, Stretch};
use crate::text_grid::shapes::{centred, shape, CellPixels, Shape};
use crate::text_grid::Underline;

pub(super) type LastShape = (char, CellPixels, Rc<Shape>);

impl Pen {
    // Table borders often repeat across the whole row. A fractional
    // cell can change size even on the same line.
    fn shape(&mut self, character: char, pixels: CellPixels) -> Rc<Shape> {
        if let Some((ch, size, shape)) = &self.last_shape {
            if (character, pixels) == (*ch, *size) {
                return shape.clone();
            }
        }
        let result = shape(character, pixels);
        self.last_shape = Some((character, pixels, result.clone()));
        result
    }

    /// The same shape in cells beside each other. A part of it that crosses
    /// the whole cell is one rectangle across them all: a frame's edge, a bar.
    pub(super) fn shapes(&mut self, line: usize, run: &ShapeRun, window: &mut Window) {
        let (top, bottom) = (self.row(line), self.row(line + 1));
        let end = self.column(run.x + run.count);
        let mut crosses: Option<Rc<Shape>> = None;
        for x in run.x..run.x + run.count {
            let (left, right) = (self.column(x), self.column(x + 1));
            let pixels = CellPixels {
                width: right - left,
                height: bottom - top,
                light: self.light,
            };
            let shape = self.shape(run.character, pixels);
            match &*shape {
                Shape::Rects(rects) => {
                    for rect in rects {
                        let is_across = rect.left == 0 && rect.right == pixels.width;
                        if is_across && crosses.is_some() {
                            continue;
                        }
                        let right = if is_across { end } else { left + rect.right };
                        let bounds =
                            self.bounds(left + rect.left, top + rect.top, right, top + rect.bottom);
                        window.paint_quad(sumi::fill(bounds, run.color));
                    }
                    crosses = Some(shape);
                }
                Shape::Shade(amount) => {
                    let bounds = self.bounds(left, top, end, bottom);
                    window.paint_quad(sumi::fill(bounds, run.color.opacity(*amount)));
                    return;
                }
                Shape::Arc {
                    goes_right,
                    goes_down,
                } => {
                    let cell = self.bounds(left, top, right, bottom);
                    self.arc(cell, pixels, (*goes_right, *goes_down), run.color, window);
                }
                Shape::Diagonals { rises, falls } => {
                    let cell = self.bounds(left, top, right, bottom);
                    self.diagonals(cell, (*rises, *falls), run.color, window);
                }
            }
        }
    }

    /// A rounded corner is one corner of a rounded outline that goes on past
    /// the cell, so its ends are on the pixels the lines beside it are on.
    fn arc(
        &self,
        cell: Bounds<Pixels>,
        pixels: CellPixels,
        (goes_right, goes_down): (bool, bool),
        color: Hsla,
        window: &mut Window,
    ) {
        let edge = |pixels: i32| px(pixels as f32 / self.scale);
        let (left, right) = centred(pixels.width, self.light);
        let (top, bottom) = centred(pixels.height, self.light);
        let beyond = size(cell.size.width * 2.0, cell.size.height * 2.0);
        let x = if goes_right {
            cell.origin.x + edge(left)
        } else {
            cell.origin.x + edge(right) - beyond.width
        };
        let y = if goes_down {
            cell.origin.y + edge(top)
        } else {
            cell.origin.y + edge(bottom) - beyond.height
        };
        let radius = cell.size.width.min(cell.size.height) / 2.0;
        let line = outline(Bounds::new(point(x, y), beyond), color, BorderStyle::Solid)
            .corner_radii(radius)
            .border_widths(edge(self.light));
        window.with_content_mask(Some(ContentMask { bounds: cell }), |window| {
            window.paint_quad(line);
        });
    }

    fn diagonals(
        &self,
        cell: Bounds<Pixels>,
        (rises, falls): (bool, bool),
        color: Hsla,
        window: &mut Window,
    ) {
        let lines = [
            (rises, cell.bottom_left(), cell.top_right()),
            (falls, cell.origin, cell.bottom_right()),
        ];
        for (_, from, to) in lines.into_iter().filter(|(is_drawn, ..)| *is_drawn) {
            let mut line = PathBuilder::stroke(px(self.light as f32 / self.scale));
            line.move_to(from);
            line.line_to(to);
            if let Ok(path) = line.build() {
                window.paint_path(path, color);
            }
        }
    }

    /// A line under a span or through it.
    pub(super) fn rule(&self, line: usize, rule: &Stretch<Rule>, window: &mut Window) {
        let top = f32::from(self.origin.y) + line as f32 * self.cell.height;
        let at = |from_top: f32| ((top + from_top) * self.scale).round() as i32;
        let (left, right) = (self.column(rule.x), self.column(rule.x + rule.width));
        let thick = self.light;
        let mut draw = |left: i32, right: i32, top: i32| {
            let bounds = self.bounds(left, top, right, top + thick);
            window.paint_quad(sumi::fill(bounds, rule.color));
        };
        let under = match rule.kind {
            Rule::Through => return draw(left, right, at(self.through)),
            Rule::Under(under) => under,
        };
        let y = at(self.under);
        let (dash, gap) = match under {
            Underline::Single => return draw(left, right, y),
            Underline::Double => {
                draw(left, right, y - thick);
                return draw(left, right, y + thick);
            }
            Underline::Curly => {
                let from = self.bounds(left, y - thick, right, y).origin;
                let style = UnderlineStyle {
                    thickness: px(thick as f32 / self.scale),
                    color: Some(rule.color),
                    wavy: true,
                };
                let width = px((right - left) as f32 / self.scale);
                return window.paint_underline(from, width, &style);
            }
            Underline::Dotted => (thick, thick),
            Underline::Dashed => (thick * 4, thick * 2),
        };
        for start in (left..right).step_by((dash + gap).max(1) as usize) {
            draw(start, (start + dash).min(right), y);
        }
    }
}
