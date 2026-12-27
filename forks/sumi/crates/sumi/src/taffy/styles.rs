//! mirin: the styles layout nodes were last made with, so that the boxes of
//! one look (a list's rows, a grid's cards) share one (`taffy::SharedStyle`):
//! what it comes to is worked out once, and a node holds a pointer.

use std::rc::Rc;

use taffy::{SharedStyle, style::Style};

/// A page has a few dozen looks; two that fall on one place take turns.
const PLACES: usize = 256;

#[derive(Default)]
pub(super) struct Styles {
    places: Vec<Option<Rc<SharedStyle>>>,
}

impl Styles {
    /// `style`, shared with the last node of the same one if it is still here.
    pub(super) fn share(&mut self, style: Style) -> Rc<SharedStyle> {
        if self.places.is_empty() {
            self.places.resize(PLACES, None);
        }
        let place = &mut self.places[place(&style)];
        match place {
            Some(kept) if ***kept == style => kept.clone(),
            _ => place.insert(SharedStyle::new(style)).clone(),
        }
    }
}

/// Where a style is kept, by the lengths that tell looks apart.
fn place(style: &Style) -> usize {
    let lengths = [
        style.size.width.into_raw(),
        style.size.height.into_raw(),
        style.min_size.width.into_raw(),
        style.flex_basis.into_raw(),
    ];
    let paddings = [
        style.padding.left.into_raw(),
        style.padding.top.into_raw(),
        style.gap.width.into_raw(),
        style.gap.height.into_raw(),
    ];
    let mut hash = u64::from(style.flex_grow.to_bits()) ^ (style.flex_direction as u64) << 40;
    hash ^= u64::from(style.flex_shrink.to_bits()) << 17;
    for raw in lengths.into_iter().chain(paddings) {
        let bits = u64::from(raw.value().to_bits()) << 8 | raw.tag() as u64;
        hash = (hash.rotate_left(23) ^ bits).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    (hash >> 56) as usize % PLACES
}
