//! mirin: retain the scaled CoreText faces used for recent runs. A row can
//! change on every frame while repeatedly alternating the same two faces.

use super::{CTFont, FontId, FontKitFont, Pixels};
use collections::FxHashMap;

const LIMIT: usize = 128;

#[derive(Default)]
pub(super) struct SizedFonts {
    entries: FxHashMap<(FontId, Pixels, bool), Face>,
}

pub(super) struct Face {
    pub font: CTFont,
    pub ascent: f32,
    pub descent: f32,
}

impl SizedFonts {
    pub fn get(
        &mut self,
        fonts: &[FontKitFont],
        id: FontId,
        size: Pixels,
        alternate: bool,
    ) -> &Face {
        let key = (id, size, alternate);
        if self.entries.len() >= LIMIT && !self.entries.contains_key(&key) {
            self.entries.clear();
        }
        self.entries.entry(key).or_insert_with(|| {
            let font = &fonts[id.0];
            let metrics = font.metrics();
            let size = f32::from(size);
            let scale = size / metrics.units_per_em as f32;
            // CoreText would otherwise form ligatures across equal successive
            // runs. Keep the first run exact for the system font's tracking.
            let points = if alternate { size.next_up() } else { size };
            Face {
                font: font.native_font().clone_with_font_size(points.into()),
                ascent: metrics.ascent * scale,
                descent: -metrics.descent * scale,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_system::AppleTextSystem;
    use sumi::{PlatformTextSystem, font, px};

    #[test]
    fn exact_and_alternating_sizes_are_distinct_and_bounded() {
        let system = AppleTextSystem::new();
        let id = system.font_id(&font("Helvetica")).unwrap();
        let mut cache = SizedFonts::default();
        let fonts = &system.0.read().fonts;
        let base = cache.get(fonts, id, px(13.), false).font.pt_size();
        let alternate = cache.get(fonts, id, px(13.), true).font.pt_size();
        assert_eq!(base, 13.);
        assert!(alternate > base);
        for size in 1..2 * LIMIT {
            cache.get(fonts, id, px(size as f32), true);
            assert!(cache.entries.len() <= LIMIT);
        }
        assert_eq!(cache.get(fonts, id, px(13.), false).font.pt_size(), base);
    }
}
