//! A one-line field longer than its box scrolls sideways to keep the caret
//! in view, as a text field does: typing at the end shows the end, Home the
//! start. The text is drawn shifted by the field's `scroll` (px, from where
//! its layout puts it). A text at the left takes its shift as it is placed
//! (`Followed`), so a letter that moves it is one frame. One at the right is
//! shifted by its layout, whose place in part pixels only the layout knows:
//! after the paint the shift is checked against where the caret landed, and
//! a change draws again. A text that fits is never shifted: where it sits
//! (the left, or the right with `textAlign: "right"`) is the layout's.
// conventions: >300 lines — one shift, how it is found and its tests; split when next touched

use std::cell::Cell;
use std::rc::Rc;

use sumi::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    StyledText, TextLayout, Window,
};

use crate::caret::caret_point;

/// Room kept after the text for the caret (it is drawn 1.5 px wide, right of
/// its glyph boundary): a right-aligned text ends this far in, and a scrolled
/// one never puts the caret under the field's edge.
pub(crate) const CARET_ROOM: f32 = 2.0;

/// Where a laid-out line sits and where the field shows it, in window px, as
/// drawn with the shift `scroll`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Line {
    /// The text's first and last x.
    pub left: f32,
    pub right: f32,
    /// The caret's x, when the field has the keyboard.
    pub caret: Option<f32>,
    /// What the field shows: its content box, less the caret's room at the right.
    pub shown_left: f32,
    pub shown_right: f32,
}

/// The shift that keeps `line`'s caret in view, from the shift it was drawn
/// with: none while the text fits; else the least move that shows the caret,
/// never leaving empty room past either end of the text.
pub(crate) fn follow(scroll: f32, line: Line) -> f32 {
    // Where each would be unshifted.
    let left = line.left + scroll;
    let right = line.right + scroll;
    if right - left <= line.shown_right - line.shown_left {
        return 0.0;
    }
    let mut next = scroll;
    if let Some(caret) = line.caret.map(|x| x + scroll) {
        if caret - next > line.shown_right {
            next = caret - line.shown_right;
        }
        if caret - next < line.shown_left {
            next = caret - line.shown_left;
        }
    }
    // Not `clamp`, which panics when its bounds cross or are NaN: a field with
    // an infinite padding (a driver's `1e39` narrows to it) gives `inf - inf`.
    let (least, most) = (left - line.shown_left, right - line.shown_right);
    let next = next.max(least).min(most);
    if next.is_finite() {
        next
    } else {
        0.0
    }
}

/// What a field needs to know to follow its caret.
#[derive(Clone)]
pub(crate) struct Follow {
    /// The shift the text is drawn with.
    pub scroll: Rc<Cell<f32>>,
    pub layout: TextLayout,
    pub text: Rc<str>,
    /// The caret is before this byte of `text`, when the field has the keyboard.
    pub caret: Option<usize>,
    /// The field's padding box, once it is placed.
    pub field: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The room at the text's left and right.
    pub padding: (f32, f32),
    /// The scale factor, for a text placed to the device pixel (`shifted`).
    pub scale: Option<f32>,
}

impl Follow {
    /// The shift that shows the caret, from the text as it is placed now
    /// (with `scroll`); `None` when it stays.
    fn next(&self) -> Option<f32> {
        let field = self.field.get()?;
        let start = self.layout.position_for_index(0)?;
        let end = self.layout.position_for_index(self.text.len())?;
        let caret = |index| caret_point(&self.layout, &self.text, index);
        let line = Line {
            left: f32::from(start.x),
            right: f32::from(end.x),
            caret: self.caret.and_then(caret).map(|at| f32::from(at.x)),
            shown_left: f32::from(field.left()) + self.padding.0,
            shown_right: f32::from(field.right()) - self.padding.1 - CARET_ROOM,
        };
        let scroll = self.scroll.get();
        let drawn = self.scale.map_or(scroll, |scale| on_grid(scroll, scale));
        let next = follow(drawn, line);
        let moves = (next - drawn).abs() >= 0.5 && (next - scroll).abs() >= SAME;
        moves.then_some(next)
    }

    /// After a paint: draw again when the shift must move.
    pub(crate) fn after_paint(&self, window: &mut Window) {
        if let Some(next) = self.next() {
            self.scroll.set(next);
            window.request_animation_frame();
        }
    }
}

/// How often a text is placed anew to find its shift: once finds it, but for
/// what rounding to device pixels moves. What is left is found after the paint.
const PLACINGS: usize = 3;

/// A one-line text at the field's left, shifted as it is placed to keep the
/// caret in view.
pub(crate) struct Followed {
    pub text: StyledText,
    pub follow: Follow,
}

/// Two shifts less apart than this are one, found from different places.
const SAME: f32 = 0.01;

/// The shift a text is drawn with for `shift`: in whole device pixels. The
/// next one is found from where the text is, so from this, or two shifts a
/// pixel apart ask for each other and a frame follows a frame for ever.
fn on_grid(shift: f32, scale: f32) -> f32 {
    -(-shift * scale).round() / scale
}

/// `bounds` moved left by `shift`, to the device pixel a layout with
/// `left: -shift` rounds it to.
fn shifted(mut bounds: Bounds<Pixels>, shift: f32, scale: f32) -> Bounds<Pixels> {
    if shift != 0.0 {
        let x = (f32::from(bounds.origin.x) * scale).round() + (-shift * scale).round();
        bounds.origin.x = sumi::px(x / scale);
    }
    bounds
}

impl Element for Followed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.text.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        for placing in 0..=PLACINGS {
            let placed = shifted(bounds, self.follow.scroll.get(), scale);
            self.text
                .prepaint(id, inspector_id, placed, state, window, cx);
            match self.follow.next().filter(|_| placing < PLACINGS) {
                Some(next) => self.follow.scroll.set(next),
                None => return,
            }
        }
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut (),
        prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text
            .paint(id, inspector_id, bounds, layout, prepaint, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{follow, on_grid, Line};

    #[test]
    fn a_line_with_no_finite_place_is_not_shifted() {
        let line = Line {
            left: f32::NEG_INFINITY,
            right: f32::INFINITY,
            caret: Some(f32::NAN),
            shown_left: f32::INFINITY,
            shown_right: f32::NEG_INFINITY,
        };
        assert_eq!(follow(0.0, line), 0.0);
    }

    /// A 100 px field showing 0..98, and a 300 px text drawn from `left`.
    fn line(left: f32, caret_from_start: Option<f32>) -> Line {
        Line {
            left,
            right: left + 300.0,
            caret: caret_from_start.map(|x| left + x),
            shown_left: 0.0,
            shown_right: 98.0,
        }
    }

    #[test]
    fn a_text_that_fits_is_never_shifted() {
        let fits = Line {
            left: 40.0,
            right: 90.0,
            caret: Some(90.0),
            shown_left: 0.0,
            shown_right: 98.0,
        };
        assert_eq!(follow(0.0, fits), 0.0);
        // It was shifted while longer; now it fits again.
        assert_eq!(
            follow(
                120.0,
                Line {
                    left: -80.0,
                    right: -30.0,
                    caret: Some(-30.0),
                    ..fits
                }
            ),
            0.0
        );
    }

    #[test]
    fn typing_at_the_end_shows_the_end() {
        // The caret after the last digit: the text's end meets the shown edge.
        let scroll = follow(0.0, line(0.0, Some(300.0)));
        assert_eq!(scroll, 202.0);
        // Drawn with it, nothing moves again.
        assert_eq!(follow(scroll, line(-scroll, Some(300.0))), scroll);
    }

    #[test]
    fn home_shows_the_start() {
        let scroll = follow(202.0, line(-202.0, Some(0.0)));
        assert_eq!(scroll, 0.0);
    }

    #[test]
    fn a_caret_in_view_moves_nothing() {
        // Scrolled to show 150..248; the caret at 200 is in view.
        assert_eq!(follow(150.0, line(-150.0, Some(200.0))), 150.0);
        // Past the shown right edge by 20: the least move.
        assert_eq!(follow(150.0, line(-150.0, Some(268.0))), 170.0);
    }

    #[test]
    fn no_empty_room_past_the_end() {
        // Shifted further than the text needs (it got shorter): back to its end.
        assert_eq!(follow(260.0, line(-260.0, None)), 202.0);
    }

    #[test]
    fn a_right_aligned_overflow_keeps_its_start_reachable() {
        // Laid out from the right edge (its start 202 px left of the field): Home brings it in.
        assert_eq!(follow(0.0, line(-202.0, Some(0.0))), -202.0);
    }
    /// Placed on whole device pixels, the caret of a line too long for its
    /// field is in view after one shift, from wherever it was.
    #[test]
    fn a_shift_is_found_once_at_any_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for step in 0..400 {
                let (before, end) = (step as f32 / 24.0, 110.0 + step as f32 / 7.0);
                let next = |scroll: f32| {
                    let drawn = on_grid(scroll, scale);
                    follow(
                        drawn,
                        Line {
                            left: -drawn,
                            right: end - drawn,
                            caret: Some(end - drawn),
                            shown_left: 0.0,
                            shown_right: 98.0,
                        },
                    )
                };
                let found = next(before);
                assert!((next(found) - found).abs() < super::SAME, "{scale} {step}");
            }
        }
    }
}
