//! The grid centres wide characters by their shaped advance. A CJK row
//! needs two positions per character. Keep the same first matching glyph as
//! LineLayout::x_for_index without restarting at column zero for each one.
use sumi::{LineLayout, Pixels};

pub(super) fn widths(line: &LineLayout) -> impl FnMut(usize, usize) -> Pixels + '_ {
    let all = move || line.runs.iter().flat_map(|run| &run.glyphs).peekable();
    let mut glyphs = all();
    let mut previous = 0;
    let mut x = move |index| {
        if index < previous {
            // A bidirectional run can ask for an earlier byte.
            glyphs = all();
        }
        previous = index;
        while glyphs.next_if(|glyph| glyph.index < index).is_some() {}
        glyphs.peek().map_or(line.width, |glyph| glyph.position.x)
    };
    move |start, end| (x(start) - x(end)).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi::{point, px, FontId, GlyphId, ShapedGlyph, ShapedRun};

    #[test]
    fn centring_matches_shaping_including_reordered_and_combining_runs() {
        let mut line = LineLayout {
            width: px(70.),
            ..Default::default()
        };
        for (face, indices) in [[0, 3, 3], [9, 6, 12]].into_iter().enumerate() {
            let glyphs = indices
                .into_iter()
                .enumerate()
                .map(|(i, index)| ShapedGlyph {
                    id: GlyphId(1),
                    position: point(px(((face * 3 + i) * 10) as f32), px(0.)),
                    index,
                    is_emoji: false,
                })
                .collect();
            line.runs.push(ShapedRun {
                font_id: FontId(face),
                glyphs,
            });
        }
        let mut width = widths(&line);
        for (start, end) in [(0, 3), (3, 6), (9, 12), (6, 9), (12, 15), (0, 15), (3, 9)] {
            let expected = (line.x_for_index(end) - line.x_for_index(start)).abs();
            assert_eq!(width(start, end), expected);
        }
    }
}
