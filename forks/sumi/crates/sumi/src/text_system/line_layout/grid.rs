//! mirin: a bounded second chance for a fixed-cell row that leaves the frame
//! and returns, as when switching screens or scrolling back. Own only shaped
//! text. Positions, cell widths, decorations and colours are applied afresh.

use super::{AsCacheKeyRef, CacheKey, CacheKeyRef, FontRun, LineLayout, LineLayoutCache};
use crate::{Pixels, SharedString};
use collections::FxHashMap;
use std::{collections::VecDeque, sync::Arc};

// Keep short rows only. An arbitrary document or a large paste must not make
// the window keep its longest lines indefinitely.
const MAX_LINES: usize = 128;
const MAX_BYTES: usize = 512;
const MAX_RUNS: usize = 96;

#[derive(Default)]
pub(super) struct GridLines {
    rows: FxHashMap<Arc<CacheKey>, Arc<LineLayout>>,
    order: VecDeque<Arc<CacheKey>>,
}

impl GridLines {
    fn remember(&mut self, key: Arc<CacheKey>, line: Arc<LineLayout>) {
        if self.order.len() == MAX_LINES
            && let Some(old) = self.order.pop_front()
        {
            self.rows.remove(&old);
        }
        self.order.push_back(key.clone());
        self.rows.insert(key, line);
    }
}

impl LineLayoutCache {
    pub(in crate::text_system) fn grid_line(
        &self,
        text: &str,
        font_size: Pixels,
        runs: &[FontRun],
    ) -> Arc<LineLayout> {
        // Grid preparation replaces control characters with spaces.
        if text.len() > MAX_BYTES || runs.len() > MAX_RUNS || text.contains('\t') {
            return self.layout_line(text, font_size, runs, None, super::super::DEFAULT_TAB_SIZE);
        }
        self.clear_if_font_generation_changed();
        let lookup = &CacheKeyRef {
            text,
            font_size,
            runs,
            wrap_width: None,
            max_lines: None,
            force_width: None,
            tab_size: 0,
        } as &dyn AsCacheKeyRef;
        let mut state = self.state.borrow_mut();
        if let Some(line) = state.current_frame.lines.get(lookup) {
            return line.clone();
        }
        let (key, line) = if let Some(pair) = state.previous_frame.lines.remove_entry(lookup) {
            pair
        } else if let Some((key, line)) = state.grid.rows.get_key_value(lookup) {
            (key.clone(), line.clone())
        } else {
            // No tab stops, wrapping or forced advances are needed for fixed cells.
            let text = SharedString::from(text);
            let line = Arc::new(
                self.platform_text_system
                    .layout_line(&text, font_size, runs),
            );
            let key = Arc::new(CacheKey::new(text, font_size, runs, None, None, None, 0));
            state.grid.remember(key.clone(), line.clone());
            (key, line)
        };
        // The same retention ranges and font-generation checks as ordinary text.
        state.current_frame.lines.insert(key.clone(), line.clone());
        state.current_frame.used_lines.push(key);
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontId, NoopTextSystem, px};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn cache() -> LineLayoutCache {
        LineLayoutCache::new(
            Arc::new(NoopTextSystem::new()),
            Arc::new(AtomicUsize::new(0)),
        )
    }

    #[test]
    fn reuse_survives_a_gap_and_participates_in_retained_ranges() {
        let cache = cache();
        let runs = [FontRun {
            len: 3,
            font_id: FontId(0),
        }];
        let first = cache.grid_line("one", px(13.), &runs);
        cache.finish_frame();
        cache.grid_line("two", px(13.), &runs);
        cache.finish_frame();
        let start = cache.layout_index();
        let again = cache.grid_line("one", px(13.), &runs);
        let end = cache.layout_index();
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(end.lines_index, start.lines_index + 1);
        cache.finish_frame();
        cache.reuse_layouts(start..end);
        assert!(Arc::ptr_eq(&first, &cache.grid_line("one", px(13.), &runs)));
        assert!(!Arc::ptr_eq(
            &first,
            &cache.grid_line("one", px(16.), &runs)
        ));
        let other = [FontRun {
            len: 3,
            font_id: FontId(1),
        }];
        assert!(!Arc::ptr_eq(
            &first,
            &cache.grid_line("one", px(13.), &other)
        ));
        cache.font_generation.fetch_add(1, Ordering::Release);
        assert!(!Arc::ptr_eq(
            &first,
            &cache.grid_line("one", px(13.), &runs)
        ));
        assert_eq!(cache.state.borrow().grid.rows.len(), 1);
    }

    #[test]
    fn old_keys_leave_together_and_long_text_uses_the_normal_cache() {
        let cache = cache();
        let run = |len| {
            [FontRun {
                len,
                font_id: FontId(0),
            }]
        };
        cache.grid_line(&"a".repeat(MAX_BYTES + 1), px(13.), &run(MAX_BYTES + 1));
        assert!(cache.state.borrow().grid.rows.is_empty());
        for i in 0..MAX_LINES * 3 {
            let text = i.to_string();
            cache.grid_line(&text, px(13.), &run(text.len()));
            cache.finish_frame();
        }
        let state = cache.state.borrow();
        assert_eq!(state.grid.rows.len(), MAX_LINES);
        assert_eq!(state.grid.order.len(), MAX_LINES);
        assert!(!state.grid.rows.keys().any(|k| k.text.as_ref() == "0"));
    }
}
