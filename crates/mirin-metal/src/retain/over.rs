//! Frames that draw only what was notified, over the last one
//! (`docs/metal/patch-frame.md`): a hover or a press on a retained subtree.
//! The root view does not render in them, so what its render does for every
//! frame that they need is done here.

use std::time::Instant;

use sumi::{Context, PatchFrame, RetainedDraw, Window};

use crate::window::RootView;

/// A frame being drawn over the last one: when it began, for the trace.
#[derive(Default)]
pub(crate) struct Over {
    began: Option<(Instant, Option<crate::counters::Counted>)>,
}

/// Whether such frames are drawn (`MIRIN_METAL_PATCH=0` draws each whole,
/// for comparing the two).
fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("MIRIN_METAL_PATCH").map_or(true, |value| value != "0"))
}

/// Have `window` draw them. Called by its root view's first render.
pub(crate) fn begin(window: &mut Window, cx: &mut Context<RootView>) {
    if !enabled() {
        return;
    }
    let view = cx.weak_entity();
    window.on_patch_frame(move |frame, window, cx| {
        if let Some(view) = view.upgrade() {
            view.update(cx, |view, cx| view.drawn_over(frame, window, cx));
        }
    });
}

impl RootView {
    fn drawn_over(&mut self, frame: PatchFrame, window: &mut Window, cx: &mut Context<Self>) {
        match frame {
            PatchFrame::Begun => {
                if crate::trace::enabled() {
                    self.over.began = Some((Instant::now(), crate::counters::read()));
                }
                self.grid = Default::default();
                self.layout.hold(true);
            }
            PatchFrame::GivenUp => {
                self.layout.hold(false);
                super::take_counts();
            }
            PatchFrame::Drawn(subtrees) => {
                self.layout.hold(false);
                for _ in 0..subtrees {
                    super::counts::count(RetainedDraw::Built);
                }
                self.frame_drawn_over(window, cx);
                self.trace_over(window);
            }
        }
    }

    fn trace_over(&mut self, window: &Window) {
        let Some((began, counted)) = self.over.began.take() else {
            return;
        };
        let traced = crate::window::scene_traced()
            .filter(|dump| dump.is_some() || !crate::check::enabled());
        if let Some(dump) = traced {
            let digest = window.last_scene_digest();
            crate::trace::log(format_args!("scene {digest:016x}"));
            if let Some(path) = dump {
                crate::window::dump_scene(path, digest, &window.last_scene_drawn());
            }
        }
        let drawn = super::take_counts();
        let ran = crate::counters::read()
            .zip(counted)
            .map(|(now, before)| now.since(before))
            .unwrap_or_default();
        crate::trace::log(format_args!(
            "patch frame {:.2}ms, retained subtrees {} built, {} redrawn, {} reused{ran}",
            began.elapsed().as_secs_f64() * 1000.0,
            drawn.built,
            drawn.redrawn,
            drawn.reused,
        ));
    }
}
