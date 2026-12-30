//! mirin: quads painted row by row, their pixels as `quad.rs` works them out.
//!
//! A quad of one colour with a border that is not dashed looks the same
//! wherever it is drawn on the same fraction of a pixel. So the pixels of it
//! that are worked out one by one (its corners and edges) are worked out
//! once, as a stamp, and kept: a wall of cards alike costs one card.

use super::color::{pixel, shown};
use super::fill::solid;
use super::painter::{Target, is_plain};
use super::quad::Shape;
use super::region::Rect;
use collections::FxHashMap;
use smallvec::SmallVec;
use std::rc::Rc;
use sumi::{BorderStyle, Quad};

/// Pixels from the first to the one after the last that are one colour:
/// the background (`None`) or that pixel.
pub(super) type Span = (i32, i32, Option<u32>);

/// A quad's rows, from its top: their spans, from its left, and where in
/// `pixels` the rest of the row is.
pub(super) struct Stamp {
    rows: Vec<(SmallVec<[Span; 2]>, u32)>,
    pixels: Vec<u32>,
}

type Key = [u32; 18];

/// The stamps made lately, and how many pixels they hold.
#[derive(Default)]
pub(super) struct Stamps(FxHashMap<Key, Rc<Stamp>>, usize);

impl Stamps {
    /// Pixels kept at most.
    const MOST: usize = 1 << 20;
}

fn key(quad: &Quad, solid: u32) -> Key {
    let bounds = &quad.bounds;
    let (radii, widths, border) = (&quad.corner_radii, &quad.border_widths, &quad.border_color);
    let (x, y) = (bounds.origin.x.0, bounds.origin.y.0);
    [
        solid,
        border.h.to_bits(),
        border.s.to_bits(),
        border.l.to_bits(),
        border.a.to_bits(),
        radii.top_left.0.to_bits(),
        radii.top_right.0.to_bits(),
        radii.bottom_right.0.to_bits(),
        radii.bottom_left.0.to_bits(),
        widths.top.0.to_bits(),
        widths.right.0.to_bits(),
        widths.bottom.0.to_bits(),
        widths.left.0.to_bits(),
        bounds.size.width.0.to_bits(),
        bounds.size.height.0.to_bits(),
        (x - x.floor()).to_bits(),
        (y - y.floor()).to_bits(),
        0,
    ]
}

impl Stamp {
    fn new(shape: &Shape, whole: Rect) -> Self {
        let mut rows = Vec::with_capacity(whole.height().max(0) as usize);
        let mut pixels = Vec::new();
        for y in whole.top..whole.bottom {
            let middle = y as f32 + 0.5;
            let spans = shape.spans(middle, whole.left, whole.right, true);
            rows.push((
                spans
                    .iter()
                    .map(|(start, end, color)| (start - whole.left, end - whole.left, *color))
                    .collect(),
                pixels.len() as u32,
            ));
            let mut x = whole.left;
            for (start, end, _) in spans
                .iter()
                .copied()
                .chain([(whole.right, whole.right, None)])
            {
                pixels.extend((x..start).map(|x| shape.at(x as f32 + 0.5, middle)));
                x = end;
            }
        }
        Self { rows, pixels }
    }

    fn paint(&self, whole: Rect, rect: Rect, solid: u32, target: &mut Target) {
        for y in rect.top..rect.bottom {
            let (spans, start) = &self.rows[(y - whole.top) as usize];
            let mut at = *start as usize;
            let mut x = whole.left;
            let all = spans
                .iter()
                .map(|(start, end, color)| (whole.left + start, whole.left + end, *color));
            for (start, end, color) in all.chain([(whole.right, whole.right, None)]) {
                for column in x.max(rect.left)..start.min(rect.right) {
                    target.blend(column, y, self.pixels[at + (column - x) as usize]);
                }
                at += (start - x) as usize;
                x = end;
                let (start, end) = (start.max(rect.left), end.min(rect.right));
                if start < end {
                    target
                        .rows
                        .paint(target.canvas.row(y, start, end), color.unwrap_or(solid));
                }
            }
        }
    }
}

pub(super) fn paint(quad: &Quad, target: &mut Target) {
    let rect = shown(&quad.bounds, &quad.content_mask.bounds, target.clip);
    if rect.is_empty() {
        return;
    }
    let solid = solid(&quad.background);
    if let Some(color) = solid.filter(|_| is_plain(quad)) {
        for y in rect.top..rect.bottom {
            target
                .rows
                .paint(target.canvas.row(y, rect.left, rect.right), color);
        }
        return;
    }
    let whole = Rect::filled(&quad.bounds);
    let Some(solid) = solid.filter(|_| quad.border_style != BorderStyle::Dashed) else {
        return by_pixel(quad, whole, rect, target);
    };
    let key = key(quad, solid);
    let stamp = match target.stamps.0.get(&key) {
        Some(stamp) => stamp.clone(),
        None => {
            let stamp = Rc::new(Stamp::new(&Shape::new(quad, target), whole));
            let stamps = &mut *target.stamps;
            stamps.1 += stamp.pixels.len() + stamp.rows.len() * 8;
            if stamps.1 > Stamps::MOST {
                stamps.0.clear();
                stamps.1 = 0;
            }
            stamps.0.insert(key, stamp.clone());
            stamp
        }
    };
    stamp.paint(whole, rect, solid, target);
}

/// A quad of gradients, stripes or dashes, which is the same nowhere else.
fn by_pixel(quad: &Quad, whole: Rect, rect: Rect, target: &mut Target) {
    let shape = Shape::new(quad, target);
    for y in rect.top..rect.bottom {
        let middle = y as f32 + 0.5;
        let mut x = rect.left;
        let spans = shape.spans(middle, whole.left, whole.right, false);
        for (start, end, _) in spans
            .iter()
            .copied()
            .chain([(rect.right, rect.right, None)])
        {
            let (start, end) = (start.clamp(x, rect.right), end.clamp(x, rect.right));
            for x in x..start {
                target.blend(x, y, shape.at(x as f32 + 0.5, middle));
            }
            x = end;
            if start < end {
                target.scratch.clear();
                let colors =
                    (start..end).map(|x| pixel(shape.fill.at(x as f32 + 0.5, middle), 1.0));
                target.scratch.extend(colors);
                target
                    .rows
                    .over(target.canvas.row(y, start, end), target.scratch);
            }
        }
    }
}
