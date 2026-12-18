//! mirin: record the four rounded edges of a shared clip once. Steadiness
//! takes extrema and flags, so repeating the same values cannot change it.
//! Each nested recording starts empty, even under exactly the same mask.

use crate::{ContentMask, Pixels, ScaledPixels};
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Last {
    mask: ContentMask<Pixels>,
    scale: f32,
    snapped: ContentMask<ScaledPixels>,
}

#[derive(Default)]
pub(crate) struct Clip(Cell<Option<Last>>);

impl Clip {
    #[inline]
    pub(crate) fn snap(
        &self,
        mask: ContentMask<Pixels>,
        scale: f32,
        compute: impl FnOnce() -> ContentMask<ScaledPixels>,
    ) -> ContentMask<ScaledPixels> {
        if let Some(last) = self.0.get()
            && last.mask == mask
            && last.scale == scale
        {
            return last.snapped;
        }
        let snapped = compute();
        self.0.set(Some(Last {
            mask,
            scale,
            snapped,
        }));
        snapped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::px;

    #[test]
    fn share_only_within_one_recording_and_at_one_mask_and_scale() {
        let outer = Clip::default();
        let inner = Clip::default();
        let calls = Cell::new(0);
        let draw = |clip: &Clip, mask: ContentMask<Pixels>, scale| {
            let actual = clip.snap(mask, scale, || {
                calls.set(calls.get() + 1);
                super::super::recording::cover(&mask, scale)
            });
            assert_eq!(actual, super::super::recording::cover(&mask, scale));
        };
        let mut mask = ContentMask::default();
        mask.bounds.size.width = px(19.25);
        draw(&outer, mask, 2.);
        draw(&outer, mask, 2.);
        draw(&inner, mask, 2.);
        draw(&outer, mask, 2.);
        assert_eq!(calls.get(), 2);
        draw(&outer, mask, 1.25);
        mask.bounds.origin.y = px(-0.25);
        draw(&outer, mask, 1.25);
        draw(&outer, mask, 1.25);
        assert_eq!(calls.get(), 4);
    }
}
