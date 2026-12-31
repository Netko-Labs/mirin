//! mirin: a focused input has one live caret, always outside retained drawings.
//! Keep its paint operation and sorted quad in sync while presenting the same
//! scene. The host sets the timing and asks for a new draw at each hold.

use super::{Background, Primitive, Scene, insert::Pending};
use scheduler::Instant;
use std::rc::Rc;

pub(super) struct CaretFade {
    /// Its operation in the sheet of the frame that drew it, and where that
    /// sheet is in the finished scene.
    pub(super) operation: u32,
    pub(super) sheet: usize,
    // A layer does not put its quads in the batch until the layer closes.
    pub(super) quad: Option<usize>,
    ink: Background,
    opacity: Box<dyn Fn(Instant) -> (f32, bool) + Send + Sync>,
}

impl Scene {
    pub(crate) fn start_caret_fade(
        &mut self,
        operation: usize,
        first_quad: usize,
        alpha: f32,
        opacity: impl Fn(Instant) -> (f32, bool) + Send + Sync + 'static,
    ) {
        if operation < self.fresh_start {
            return;
        }
        let operation = self.fresh_from + (operation - self.fresh_start) as u32;
        // In the open layer, or painted already.
        let pending = self
            .pending
            .last_mut()
            .and_then(|(_, pending)| match pending {
                Pending::Primitive {
                    primitive: Primitive::Quad(quad),
                    under,
                    ..
                } if under.op == operation => Some(quad),
                _ => None,
            });
        let is_pending = pending.is_some();
        let Some(quad) = pending.or_else(|| {
            let last = self.fresh.quads.last_mut()?;
            (last.under.op == operation).then_some(&mut last.primitive)
        }) else {
            return; // clipped away or transparent
        };
        let ink = quad.background;
        let faded = ink.opacity(alpha);
        let index = if is_pending {
            None
        } else if let Some(batch) = self.quads.get_mut(first_quad) {
            batch.background = faded;
            Some(first_quad)
        } else {
            return;
        };
        quad.background = faded;
        self.caret = Some(CaretFade {
            operation,
            sheet: 0,
            quad: index,
            ink,
            opacity: Box::new(opacity),
        });
    }

    // The sort is stable for equal draw orders. Compute the caret's destination
    // once per fade instead of carrying a new identifier in every GPU quad.
    pub(super) fn locate_caret(&mut self) {
        let Some(fade) = &mut self.caret else { return };
        let Some(index) = fade.quad else {
            self.caret = None;
            return;
        };
        let order = self.quads[index].order;
        let earlier = self.quads[..index]
            .iter()
            .filter(|q| q.order <= order)
            .count();
        let later = self.quads[index + 1..]
            .iter()
            .filter(|q| q.order < order)
            .count();
        fade.quad = Some(earlier + later);
    }

    pub(crate) fn fading_caret(&self) -> Option<String> {
        let quad = &self.quads[self.caret.as_ref()?.quad?];
        let (at, mask) = (quad.bounds, &quad.content_mask);
        Some(format!("bounds: {at:?}, content_mask: {mask:?}"))
    }

    /// Only an ending fade needs to reconsider the scene's presentation cadence.
    pub(crate) fn advance_caret(&mut self, now: Instant) -> bool {
        let Some(fade) = &self.caret else {
            return false;
        };
        let (alpha, active) = (fade.opacity)(now);
        let background = fade.ink.opacity(alpha);
        if let Some(index) = fade.quad {
            self.quads[index].background = background;
        }
        // What a later frame would copy.
        if let Some(sheet) = self.sheets.get_mut(fade.sheet) {
            let quads = &mut Rc::make_mut(sheet).quads;
            let mut last_first = quads.iter_mut().rev();
            if let Some(quad) = last_first.find(|quad| quad.under.op == fade.operation) {
                quad.primitive.background = background;
            }
        }
        if !active {
            self.caret = None;
        }
        !active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, ContentMask, Quad, ScaledPixels, hsla, point, size};
    use crate::{Context, IntoElement, Render, Styled, TestAppContext, Window, canvas, px};
    use std::{cell::Cell, rc::Rc, time::Duration};

    struct Input(Rc<Cell<usize>>);

    impl Render for Input {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            let start = cx.background_executor().now();
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    window.paint_fading_caret(bounds, hsla(0., 0., 0.2, 0.8), 0., move |now| {
                        let alpha = (now - start).as_secs_f32().min(1.);
                        (alpha, alpha < 1.)
                    });
                },
            )
            .size(px(10.))
        }
    }

    #[crate::test]
    fn a_window_presents_the_fade_without_rendering_the_view_again(cx: &mut TestAppContext) {
        let renders = Rc::new(Cell::new(0));
        let counter = renders.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Input(counter));
        cx.run_until_parked();
        let before = renders.get();
        for (step, alpha, active) in [(0, 0., true), (500, 0.4, true), (500, 0.8, false)] {
            cx.executor().advance_clock(Duration::from_millis(step));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.advance_scene_animations(cx);
                let scene = &window.rendered_frame.scene;
                assert_eq!(scene.animation_frame_interval().is_some(), active);
                assert_eq!(scene.quads.len(), 1);
                assert_eq!(
                    scene.quads[0].background.as_solid().map(|ink| ink.a),
                    Some(alpha)
                );
            });
            assert_eq!(renders.get(), before);
        }
    }

    fn rect(x: f32) -> Quad {
        let bounds = Bounds::new(
            point(ScaledPixels(x), ScaledPixels(0.)),
            size(ScaledPixels(2.), ScaledPixels(10.)),
        );
        Quad {
            bounds,
            content_mask: ContentMask { bounds },
            background: hsla(0., 0., 0.2, 0.8).into(),
            ..Quad::default()
        }
    }

    fn insert(scene: &mut Scene, now: Instant, quad: Quad) {
        let op = scene.len();
        let index = scene.quads.len();
        scene.insert_primitive(quad);
        scene.start_caret_fade(op, index, 0., move |at| {
            let t = (at - now).as_secs_f32().min(1.);
            (t, t < 1.)
        });
    }

    fn colors(scene: &Scene) -> Vec<Background> {
        scene.quads.iter().map(|quad| quad.background).collect()
    }

    #[test]
    fn only_the_caret_changes_across_presentations_even_after_a_stable_sort() {
        let mut scene = Scene::default();
        let now = Instant::now();
        scene.insert_primitive(rect(0.));
        scene.insert_primitive(rect(5.));
        insert(&mut scene, now, rect(10.));
        scene.insert_primitive(rect(15.));
        scene.insert_primitive(rect(20.));
        // A later operation goes to the front. Equal orders keep their order.
        for (quad, order) in scene.quads.iter_mut().zip([3, 2, 2, 1, 0]) {
            quad.order = order;
        }
        scene.finish();
        let ink = rect(0.).background;
        assert_eq!(colors(&scene), [ink, ink, ink, ink.opacity(0.), ink]);
        assert_eq!(scene.animation_frame_interval(), Some(Duration::ZERO));
        assert!(!scene.advance_caret(now + Duration::from_millis(500)));
        assert_eq!(colors(&scene), [ink, ink, ink, ink.opacity(0.5), ink]);
        assert!(scene.advance_caret(now + Duration::from_secs(1)));
        assert_eq!(colors(&scene), [ink; 5]);
        assert!(scene.animation_frame_interval().is_none());
        assert!(!scene.advance_caret(now + Duration::from_secs(2)));
    }

    #[test]
    fn a_layer_batches_its_caret_when_it_closes_and_clear_forgets_the_indices() {
        let mut scene = Scene::default();
        let now = Instant::now();
        scene.push_layer();
        scene.insert_primitive(rect(0.));
        scene.push_layer();
        insert(&mut scene, now, rect(5.));
        scene.pop_layer();
        scene.insert_primitive(rect(10.));
        scene.pop_layer();
        scene.finish();
        let ink = rect(0.).background;
        assert!(!scene.advance_caret(now + Duration::from_millis(250)));
        for quad in &scene.quads {
            let alpha = if quad.bounds.origin.x == ScaledPixels(5.) {
                0.25
            } else {
                1.
            };
            assert_eq!(quad.background, ink.opacity(alpha));
        }
        assert_eq!(scene.quads.len(), 3);
        let kept = |scene: &Scene| {
            scene.sheets[0]
                .quads
                .iter()
                .map(|quad| quad.primitive.background)
                .collect::<Vec<_>>()
        };
        assert_eq!(kept(&scene), [ink, ink, ink.opacity(0.25)]);
        scene.clear();
        assert!(scene.animation_frame_interval().is_none());
        assert!(!scene.advance_caret(now));
    }

    #[test]
    fn a_missing_batch_outside_a_layer_keeps_the_original_ink() {
        let mut scene = Scene::default();
        let ink = rect(0.).background;
        scene.insert_primitive(rect(0.));
        scene.start_caret_fade(0, 1, 0., |_| (0., true));
        assert!(scene.caret.is_none());
        assert_eq!(colors(&scene), [ink]);
        assert_eq!(scene.fresh.quads[0].primitive.background, ink);
    }

    #[test]
    fn a_clipped_caret_never_takes_a_neighbours_quad() {
        let mut scene = Scene::default();
        scene.insert_primitive(rect(0.));
        let mut hidden = rect(10.);
        hidden.content_mask = rect(20.).content_mask;
        insert(&mut scene, Instant::now(), hidden);
        scene.finish();
        assert!(scene.animation_frame_interval().is_none());
        assert_eq!(colors(&scene), [rect(0.).background]);
    }
}
