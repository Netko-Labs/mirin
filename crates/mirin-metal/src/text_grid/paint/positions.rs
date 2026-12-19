//! A fresh terminal screen often lays out the same line in each row.
//! Reuse horizontal placement only for the same shapes and cell geometry.
//! The caller supplies colours, translated glyphs and a fresh baseline.
use super::{advances, Row};
use std::sync::Arc;
use sumi::{px, FontId, GlyphId, LineLayout, Pixels};

pub(super) struct Glyph {
    pub face: FontId,
    pub x: Pixels,
    pub y: Pixels,
    pub cluster: usize,
    #[cfg(target_os = "macos")]
    pub index: usize,
    pub id: GlyphId,
    pub emoji: bool,
}

#[derive(Default)]
pub(super) struct Positions {
    layout: Option<Arc<LineLayout>>,
    geometry: Vec<(usize, usize, u32, u32, bool)>,
    origin: Pixels,
    cell_width: f32,
    glyphs: Vec<Glyph>,
}

impl Positions {
    pub(super) fn line(
        &mut self,
        row: &Row,
        layout: &Arc<LineLayout>,
        width: f32,
        origin: Pixels,
    ) -> &[Glyph] {
        let geometry = || {
            row.clusters
                .iter()
                .map(|c| (c.start, c.end, c.x, c.width, c.is_centred))
        };
        if self
            .layout
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, layout))
            && self.origin == origin
            && self.cell_width == width
            && self.geometry.iter().copied().eq(geometry())
        {
            return &self.glyphs;
        }
        self.origin = origin;
        self.cell_width = width;
        self.layout = Some(layout.clone());
        self.geometry.clear();
        self.geometry.extend(geometry());
        let mut advance = advances::widths(layout);
        let mut last: Option<(usize, u32, Pixels)> = None;
        self.glyphs.clear();
        for run in &layout.runs {
            for glyph in &run.glyphs {
                let Some(index) = row.glyph_cluster(glyph.index, last.map(|(i, _, _)| i)) else {
                    continue;
                };
                let cluster = &row.clusters[index];
                let cell = cluster.column(glyph.index);
                // Combining glyphs in one cell have one shift, preserving
                // the offsets the shaper gave them relative to one another.
                let shift = match last {
                    Some((was, x, shift)) if was == index && x == cell => shift,
                    _ => {
                        let mut column = px(cell as f32 * width);
                        if cluster.is_centred {
                            let cells = px(cluster.width as f32 * width);
                            column += (cells - advance(cluster.start, cluster.end)) / 2.0;
                        }
                        column - glyph.position.x
                    }
                };
                last = Some((index, cell, shift));
                self.glyphs.push(Glyph {
                    face: run.font_id,
                    x: origin + shift + glyph.position.x,
                    y: glyph.position.y,
                    cluster: index,
                    #[cfg(target_os = "macos")]
                    index: glyph.index,
                    id: glyph.id,
                    emoji: glyph.is_emoji,
                });
            }
        }
        &self.glyphs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_grid::GridSpan;
    use sumi::{point, ShapedGlyph, ShapedRun};

    fn line(face: usize) -> Arc<LineLayout> {
        Arc::new(LineLayout {
            width: px(17.),
            len: 4,
            runs: vec![ShapedRun {
                font_id: FontId(face),
                glyphs: [0, 1, 1]
                    .into_iter()
                    .zip([0., 7., 9.])
                    .map(|(index, x)| ShapedGlyph {
                        id: GlyphId(1),
                        position: point(px(x), px(-1.)),
                        index,
                        is_emoji: false,
                    })
                    .collect(),
            }],
            ..Default::default()
        })
    }

    #[test]
    fn placement_follows_the_layout_and_cells_including_marks_and_gaps() {
        let mut row = Row::new(
            &[
                GridSpan {
                    width: 1,
                    text: "a".into(),
                    ..Default::default()
                },
                GridSpan {
                    x: 3,
                    width: 2,
                    text: "界".into(),
                    ..Default::default()
                },
            ],
            0xffffff00,
        );
        let mut placements = Positions::default();
        let layout = line(1);
        let mut positions = |row: &Row, layout: &Arc<LineLayout>, width, origin| {
            placements
                .line(row, layout, width, px(origin))
                .iter()
                .map(|g| (g.face.0, f32::from(g.x)))
                .collect::<Vec<_>>()
        };
        let first = [(1, 0.), (1, 35.), (1, 37.)];
        assert_eq!(positions(&row, &layout, 10., 0.), first);
        row.clusters[1].color = sumi::black();
        assert_eq!(positions(&row, &layout, 10., 0.), first);
        assert_eq!(
            positions(&row, &layout, 10., 4.),
            [(1, 4.), (1, 39.), (1, 41.)]
        );
        assert_eq!(
            positions(&row, &layout, 8., 4.),
            [(1, 4.), (1, 31.), (1, 33.)]
        );
        row.clusters[1].x = 2;
        assert_eq!(
            positions(&row, &layout, 8., 4.),
            [(1, 4.), (1, 23.), (1, 25.)]
        );
        row.clusters[1].is_centred = false;
        assert_eq!(
            positions(&row, &layout, 8., 4.),
            [(1, 4.), (1, 20.), (1, 22.)]
        );
        assert_eq!(
            positions(&row, &line(2), 8., 4.),
            [(2, 4.), (2, 20.), (2, 22.)]
        );
    }
}
