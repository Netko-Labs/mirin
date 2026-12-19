//! The box-drawing (U+2500 to U+257F) and block (U+2580 to U+259F)
//! characters as shapes that fill their cell, so the lines of a frame join
//! from cell to cell and from row to row, which a font's glyphs, as tall as
//! the font and not as the cell, don't.
//!
//! Every shape is in whole device pixels from its cell's corner. Those made
//! of rectangles don't overlap themselves, so a translucent colour is even.

mod arms;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Whether `character` is drawn as a shape, not as a glyph.
pub(super) fn is_shape(character: char) -> bool {
    ('\u{2500}'..='\u{259f}').contains(&character)
}

/// A rectangle in device pixels from its cell's corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Rect {
    pub top: i32,
    pub left: i32,
    pub bottom: i32,
    pub right: i32,
}

impl Rect {
    fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Rect {
            top,
            left,
            bottom,
            right,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Shape {
    Rects(Vec<Rect>),
    /// The whole cell in this much of the colour.
    Shade(f32),
    /// A quarter circle between the middles of two edges.
    Arc {
        goes_right: bool,
        goes_down: bool,
    },
    /// A line from corner to corner: up to the right, down to the right, or both.
    Diagonals {
        rises: bool,
        falls: bool,
    },
}

/// A cell in device pixels, and how thick its light lines are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct CellPixels {
    pub width: i32,
    pub height: i32,
    pub light: i32,
}

thread_local!(static SHAPES: RefCell<HashMap<(char, CellPixels), Rc<Shape>>> = RefCell::default());

/// The most shapes kept: every character in two widths and two heights of
/// cell (a cell's size in pixels differs by one where it is a fraction).
const MAX_KEPT: usize = 4 * 160;

/// The shape of a character `is_shape` says is one, kept for the next time.
pub(super) fn shape(character: char, cell: CellPixels) -> Rc<Shape> {
    SHAPES.with_borrow_mut(|shapes| {
        if let Some(found) = shapes.get(&(character, cell)) {
            return found.clone();
        }
        if shapes.len() >= MAX_KEPT {
            shapes.clear();
        }
        let made = Rc::new(make(character, cell));
        shapes.insert((character, cell), made.clone());
        made
    })
}

fn make(character: char, cell: CellPixels) -> Shape {
    let CellPixels {
        width,
        height,
        light,
    } = cell;
    let dashes = |count, is_heavy, is_vertical| {
        let thick = if is_heavy { light + 2 } else { light };
        Shape::Rects(dashes(count, thick, is_vertical, width, height))
    };
    let arc = |goes_right, goes_down| Shape::Arc {
        goes_right,
        goes_down,
    };
    let diagonals = |rises, falls| Shape::Diagonals { rises, falls };
    match character {
        '┄' => dashes(3, false, false),
        '┅' => dashes(3, true, false),
        '┆' => dashes(3, false, true),
        '┇' => dashes(3, true, true),
        '┈' => dashes(4, false, false),
        '┉' => dashes(4, true, false),
        '┊' => dashes(4, false, true),
        '┋' => dashes(4, true, true),
        '╌' => dashes(2, false, false),
        '╍' => dashes(2, true, false),
        '╎' => dashes(2, false, true),
        '╏' => dashes(2, true, true),
        '╭' => arc(true, true),
        '╮' => arc(false, true),
        '╯' => arc(false, false),
        '╰' => arc(true, false),
        '╱' => diagonals(true, false),
        '╲' => diagonals(false, true),
        '╳' => diagonals(true, true),
        '░' => Shape::Shade(0.25),
        '▒' => Shape::Shade(0.5),
        '▓' => Shape::Shade(0.75),
        _ => Shape::Rects(
            arms::arms(character, width, height, light)
                .unwrap_or_else(|| block(character, width, height)),
        ),
    }
}

/// `count` dashes along the cell, half a gap at each end, so the dashes of
/// cells beside each other are evenly apart.
fn dashes(count: i32, thick: i32, is_vertical: bool, width: i32, height: i32) -> Vec<Rect> {
    let (along, across) = if is_vertical {
        (height, width)
    } else {
        (width, height)
    };
    let (start, end) = centred(across, thick);
    (0..count)
        .map(|index| {
            let (from, to) = (index * along / count, (index + 1) * along / count);
            let gap = ((to - from) / 3).max(1);
            let (from, to) = (from + gap / 2, to - (gap - gap / 2));
            if is_vertical {
                Rect::new(start, from, end, to)
            } else {
                Rect::new(from, start, to, end)
            }
        })
        .filter(|dash| dash.right > dash.left && dash.bottom > dash.top)
        .collect()
}

const UPPER_LEFT: u32 = 1;
const UPPER_RIGHT: u32 = 2;
const LOWER_LEFT: u32 = 4;
const LOWER_RIGHT: u32 = 8;

/// A block element: eighths of the cell from an edge, or quarters of it.
fn block(character: char, width: i32, height: i32) -> Vec<Rect> {
    let eighths = |length: i32, count: i32| (length * count + 4) / 8;
    let code = character as i32;
    let rect = match character {
        '▀' => Rect::new(0, 0, width, eighths(height, 4)),
        '▁'..='█' => Rect::new(0, eighths(height, 0x2588 - code), width, height),
        '▉'..='▏' => Rect::new(0, 0, eighths(width, 0x2590 - code), height),
        '▐' => Rect::new(eighths(width, 4), 0, width, height),
        '▔' => Rect::new(0, 0, width, eighths(height, 1)),
        '▕' => Rect::new(eighths(width, 7), 0, width, height),
        _ => return quarters(character, width, height),
    };
    vec![rect]
}

fn quarters(character: char, width: i32, height: i32) -> Vec<Rect> {
    let filled = match character {
        '▖' => LOWER_LEFT,
        '▗' => LOWER_RIGHT,
        '▘' => UPPER_LEFT,
        '▙' => UPPER_LEFT | LOWER_LEFT | LOWER_RIGHT,
        '▚' => UPPER_LEFT | LOWER_RIGHT,
        '▛' => UPPER_LEFT | UPPER_RIGHT | LOWER_LEFT,
        '▜' => UPPER_LEFT | UPPER_RIGHT | LOWER_RIGHT,
        '▝' => UPPER_RIGHT,
        '▞' => UPPER_RIGHT | LOWER_LEFT,
        '▟' => UPPER_RIGHT | LOWER_LEFT | LOWER_RIGHT,
        _ => 0,
    };
    let (across, down) = ((width + 1) / 2, (height + 1) / 2);
    let quarters = [
        (UPPER_LEFT, Rect::new(0, 0, across, down)),
        (UPPER_RIGHT, Rect::new(across, 0, width, down)),
        (LOWER_LEFT, Rect::new(0, down, across, height)),
        (LOWER_RIGHT, Rect::new(across, down, width, height)),
    ];
    let drawn: Vec<Rect> = quarters
        .into_iter()
        .filter(|(quarter, _)| filled & quarter != 0)
        .map(|(_, rect)| rect)
        .collect();
    disjoint(&drawn)
}

/// Where a line `thick` pixels thick is in the middle of `length`.
pub(super) fn centred(length: i32, thick: i32) -> (i32, i32) {
    let start = (length - thick).div_euclid(2);
    (start, start + thick)
}

/// What `rects` cover, as rectangles that don't overlap.
fn disjoint(rects: &[Rect]) -> Vec<Rect> {
    let mut edges: Vec<i32> = rects.iter().flat_map(|r| [r.top, r.bottom]).collect();
    edges.sort_unstable();
    edges.dedup();
    let mut out: Vec<Rect> = Vec::new();
    for band in edges.windows(2) {
        let (top, bottom) = (band[0], band[1]);
        let mut spans: Vec<(i32, i32)> = rects
            .iter()
            .filter(|r| r.top <= top && bottom <= r.bottom && r.left < r.right)
            .map(|r| (r.left, r.right))
            .collect();
        spans.sort_unstable();
        let mut merged: Vec<(i32, i32)> = Vec::new();
        for (left, right) in spans {
            match merged.last_mut() {
                Some(last) if left <= last.1 => last.1 = last.1.max(right),
                _ => merged.push((left, right)),
            }
        }
        for (left, right) in merged {
            match out
                .iter_mut()
                .find(|r| r.bottom == top && r.left == left && r.right == right)
            {
                Some(above) => above.bottom = bottom,
                None => out.push(Rect::new(left, top, right, bottom)),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
