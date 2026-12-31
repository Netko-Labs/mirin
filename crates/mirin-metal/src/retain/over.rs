//! Frames that draw only what changed, over the last one
//! (`docs/metal/patch-frame.md`): a hover or a press on a retained subtree,
//! or a patch that only sets nodes inside some. The root view does not
//! render in them, so what its render does for every frame that they need
//! is done here.

use std::collections::BTreeSet;
use std::time::Instant;

use sumi::{Context, PatchFrame, RetainedDraw, Window};

use super::bumped::Bumped;
use crate::patch::{Applied, Touched};
use crate::window::RootView;

#[derive(Default)]
pub(crate) struct Over {
    /// When the frame being drawn over the last one began, for the trace.
    began: Option<(Instant, Option<crate::counters::Counted>)>,
    /// What the patches since the last render changed.
    changed: Vec<Bumped>,
    /// Where the nodes they set are. A row that changed is laid out as it
    /// was if it can be drawn over the last frame, so the lists hear of it
    /// only when a whole frame is drawn (`settle_rows`).
    pub(super) rows: BTreeSet<Vec<usize>>,
}

/// Whether such frames are drawn (`MIRIN_METAL_PATCH=0` draws each whole,
/// for comparing the two).
fn enabled() -> bool {
    #[cfg(test)]
    if WHOLE.get() {
        return false;
    }
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("MIRIN_METAL_PATCH").map_or(true, |value| value != "0"))
}

#[cfg(test)]
thread_local! {
    static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DRAWN_OVER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// While held, a window that opens draws each frame whole.
#[cfg(test)]
pub(super) struct DrawnWhole;

#[cfg(test)]
impl DrawnWhole {
    pub(super) fn begin() -> Self {
        WHOLE.set(true);
        Self
    }
}

#[cfg(test)]
impl Drop for DrawnWhole {
    fn drop(&mut self) {
        WHOLE.set(false);
    }
}

/// The frames drawn over the last one since the last call.
#[cfg(test)]
pub(super) fn take_drawn_over() -> usize {
    DRAWN_OVER.take()
}

/// Have the live subtree `view` names drawn, or the window.
pub(crate) fn draw_live(view: Option<sumi::EntityId>, cx: &mut Context<RootView>) {
    match view {
        Some(view) => sumi::App::notify(cx, view),
        None => cx.notify(),
    }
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
    /// A patch changed nothing but what is drawn of a few nodes inside kept
    /// subtrees: held until it is known whether those can be drawn alone
    /// (`notify_changed`). Whether it is held.
    pub(crate) fn hold_changed(
        &mut self,
        applied: &Applied,
        bumped: Option<Bumped>,
        cx: &mut sumi::App,
    ) -> bool {
        let Some(bumped) = bumped.filter(|_| enabled() && applied.touched == Touched::NONE) else {
            return false;
        };
        self.sync_fields(applied, cx);
        self.over.changed.push(bumped);
        self.over.rows.extend(applied.set_slots.iter().cloned());
        true
    }

    /// Have the window draw what the turn's trees changed: the subtrees
    /// alone, when all of it was held and the last frame drew them.
    /// `held`: whether all of it was.
    pub(crate) fn notify_changed(
        &mut self,
        held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = std::mem::take(&mut self.over.changed);
        let views = || {
            changed
                .iter()
                .flat_map(|bumped| bumped.innermost.iter().copied())
        };
        let alone = held
            && self.reveals.is_empty()
            && views().next().is_some()
            && views().all(|view| window.draws_retained(view));
        if !alone {
            self.settle_rows();
            cx.notify();
            return;
        }
        for (view, version) in changed.iter().flat_map(|bumped| &bumped.versions) {
            window.patch_retained(*view, *version);
        }
        for view in views() {
            sumi::App::notify(cx, view);
        }
    }

    /// A field changed: its text, or its caret. The subtree it was drawn in
    /// is drawn alone, or the window where it was in none.
    pub(crate) fn draw_field(&self, id: &str, cx: &mut Context<Self>) {
        let drawn_in = self.inputs.get(id).and_then(|state| state.drawn_in);
        draw_live(drawn_in, cx);
    }

    /// The lists forget the heights of the rows held: a whole frame lays
    /// them out, or the tree is about to change around them.
    pub(crate) fn settle_rows(&mut self) {
        let rows = std::mem::take(&mut self.over.rows);
        if !rows.is_empty() {
            let rows: Vec<_> = rows.into_iter().collect();
            crate::list::sync_set(&mut self.lists, &self.tree, &rows);
        }
    }

    fn drawn_over(&mut self, frame: PatchFrame, window: &mut Window, cx: &mut Context<Self>) {
        match frame {
            PatchFrame::Begun => {
                if crate::trace::enabled() {
                    self.over.began = Some((Instant::now(), crate::counters::read()));
                }
                self.grid = Default::default();
                self.layout.hold();
                self.caret_blink.begin();
            }
            PatchFrame::GivenUp => {
                self.layout.release(false);
                super::take_counts();
            }
            PatchFrame::Drawn(subtrees) => {
                #[cfg(test)]
                DRAWN_OVER.set(DRAWN_OVER.get() + 1);
                for id in self.layout.release(true) {
                    self.events.resize(&id);
                }
                self.over.rows.clear();
                self.drawn_generation = self.tree.generation();
                for _ in 0..subtrees {
                    super::counts::count(RetainedDraw::Built);
                }
                if self.caret_blink.is_known() {
                    self.caret_wake.set(self.caret_blink.end(), cx);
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
        let traced =
            crate::window::scene_traced().filter(|dump| dump.is_some() || !crate::check::enabled());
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
