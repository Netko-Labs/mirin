//! mirin: a frame that draws only the retained subtrees that were notified,
//! over the last frame (`docs/metal/patch-frame.md`). `Window::draw` tries
//! it first; what it can't show to be what a whole frame draws, it leaves
//! to one.
// conventions: >300 lines — one frame drawn over the last, from its conditions to its end; split when next touched

use std::rc::Weak;

use super::*;
use crate::elements::{Drawn, Spot, is_in_live};

#[cfg(test)]
mod live_tests;
mod splice;

type PatchHook = Rc<dyn Fn(PatchFrame, &mut Window, &mut App)>;

/// The most subtrees drawn over in a frame.
const SPOTS_MOST: usize = 16;

/// The most frames in a row drawn over a whole one: what those lay out and
/// no longer use stays until the next whole frame.
const IN_A_ROW_MOST: u32 = 240;

/// What happens to a frame that draws only what was notified
/// ([`Window::on_patch_frame`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchFrame {
    /// It begins: what is prepainted until it ends is laid out where it was.
    Begun,
    /// This many retained subtrees were drawn over the last frame.
    Drawn(usize),
    /// A whole frame is drawn instead, now.
    GivenUp,
}

/// What every element may read that a whole frame was drawn with.
#[derive(PartialEq)]
struct Surroundings {
    focus: Option<FocusId>,
    active: bool,
    viewport_size: Size<Pixels>,
    scale_factor: f32,
    rem_size: Pixels,
    modality: InputModality,
    root: Option<EntityId>,
}

#[derive(Default)]
pub(crate) struct Patching {
    hook: Option<PatchHook>,
    /// The drawings of the subtrees that may be drawn over, by their views.
    known: FxHashMap<EntityId, SmallVec<[Weak<RefCell<Drawn>>; 1]>>,
    known_kept: usize,
    /// The views notified since the last frame.
    notified: Vec<EntityId>,
    /// The versions their content is now of (`Window::patch_retained`).
    versions: Vec<(EntityId, u64)>,
    whole: Option<Surroundings>,
    in_a_row: u32,
}

/// The fewest subtrees known before any that are gone are looked for.
const KNOWN_PRUNED_PAST: usize = 1024;

impl Patching {
    pub(crate) fn know(&mut self, view: EntityId, drawn: &Rc<RefCell<Drawn>>) {
        if self.known.len() > 2 * self.known_kept.max(KNOWN_PRUNED_PAST) {
            self.known
                .retain(|_, records| records.iter().any(|record| record.strong_count() > 0));
            self.known_kept = self.known.len();
        }
        let records = self.known.entry(view).or_default();
        records.retain(|record| record.strong_count() > 0);
        records.push(Rc::downgrade(drawn));
    }

    pub(super) fn hear(&mut self, views: impl Iterator<Item = EntityId>) {
        self.notified.clear();
        self.notified.extend(views);
    }

    /// The version `view`'s subtree is of once what was notified is drawn.
    pub(crate) fn version(&self, view: EntityId, drawn: u64) -> u64 {
        let told = self.versions.iter().find(|(told, _)| *told == view);
        told.map_or(drawn, |(_, version)| *version)
    }

    /// The one drawn subtree `view` names.
    fn record(&self, view: EntityId) -> Option<Rc<RefCell<Drawn>>> {
        let mut alive = self.known.get(&view)?.iter().filter_map(Weak::upgrade);
        let record = alive.next()?;
        alive.next().is_none().then_some(record)
    }
}

/// What is under the pointer besides `spots`' hitboxes, in order, and
/// whether each is hovered.
fn hit_around(hit_test: &HitTest, spots: &[Spot]) -> SmallVec<[(HitboxId, bool); 8]> {
    hit_test
        .ids
        .iter()
        .enumerate()
        .filter(|(_, id)| !spots.iter().any(|spot| spot.hitboxes.contains(id)))
        .map(|(index, id)| (*id, index < hit_test.hover_hitbox_count))
        .collect()
}

impl Window {
    /// Draw frames in which only patchable retained subtrees were notified
    /// ([`crate::Retained::patchable`]) by drawing those over the last
    /// frame: nothing around them is built, and the root view does not
    /// render. `hook` hears of each such frame, in place of the root's
    /// render. Without a hook every frame is drawn whole.
    pub fn on_patch_frame(&mut self, hook: impl Fn(PatchFrame, &mut Window, &mut App) + 'static) {
        self.patching.hook = Some(Rc::new(hook));
    }

    /// Whether `view` names a patchable retained subtree the last frame
    /// drew.
    pub fn draws_retained(&self, view: EntityId) -> bool {
        self.patching.hook.is_some()
            && self
                .patching
                .record(view)
                .is_some_and(|record| record.borrow().is_drawn())
    }

    /// The content of the retained subtree `view` is now `version`, and all
    /// that changed since the last frame is in subtrees notified, in it or
    /// itself: when those are drawn over the last frame, it is of that
    /// version, and the next whole frame does not build it again.
    pub fn patch_retained(&mut self, view: EntityId, version: u64) {
        // A window not drawn for long (hidden) is told again and again.
        let versions = &mut self.patching.versions;
        match versions.iter_mut().find(|(told, _)| *told == view) {
            Some(told) => told.1 = version,
            None => versions.push((view, version)),
        }
    }

    /// An element of `view` was pressed or let go; `styled`: that shows.
    /// Where frames may be drawn over the last one, a press that shows
    /// nothing asks for none, and one in a retained subtree for that alone.
    pub(crate) fn refresh_pressed(&mut self, view: EntityId, styled: bool, cx: &mut App) {
        let alone = self.patching.hook.is_some() && (!styled || self.draws_retained(view));
        if !alone {
            self.refresh();
        }
        if styled {
            cx.notify(view);
        }
    }

    fn surroundings(&self) -> Surroundings {
        Surroundings {
            focus: self.focus,
            active: self.active.get(),
            viewport_size: self.viewport_size,
            scale_factor: self.scale_factor(),
            rem_size: self.rem_size(),
            modality: self.last_input_modality,
            root: self.root.as_ref().map(|root| root.entity_id()),
        }
    }

    /// A whole frame was drawn: what the next may be drawn over.
    pub(super) fn note_whole_frame(&mut self) {
        self.patching.versions.clear();
        if self.patching.hook.is_some() {
            self.patching.whole = Some(self.surroundings());
            self.patching.in_a_row = 0;
        }
    }

    /// Whether nothing but the views notified can differ from the last
    /// frame.
    fn may_patch(&mut self, cx: &App) -> bool {
        self.a11y.sync_active_flag();
        #[cfg(feature = "profiler")]
        if self.debug_frame_overlay.mode() != DebugFrameOverlayMode::Hidden {
            return false;
        }
        let last = &self.rendered_frame;
        !self.refreshing
            && !self.patching.notified.is_empty()
            && self.patching.notified.len() <= SPOTS_MOST
            && self.patching.in_a_row < IN_A_ROW_MOST
            && !last.cached_views
            && last.deferred_draws.is_empty()
            && last.tooltip_requests.is_empty()
            && self.tooltip_bounds.is_none()
            && self.prompt.is_none()
            && !cx.has_active_drag()
            && !self.a11y.is_active()
            && self.patching.whole.as_ref() == Some(&self.surroundings())
    }

    /// Draw what was notified over the last frame. `false`: a whole frame
    /// must be drawn, as if this had not been tried.
    pub(super) fn patch_frame(&mut self, cx: &mut App) -> bool {
        let Some(hook) = self.patching.hook.clone() else {
            return false;
        };
        if !self.may_patch(cx) {
            return false;
        }
        self.invalidator.set_phase(DrawPhase::Prepaint);
        let mut spots: SmallVec<[Spot; 2]> = SmallVec::new();
        let found = self.find_spots(&mut spots);
        let drawn = found && {
            hook(PatchFrame::Begun, self, cx);
            let drawn = self.draw_spots(&mut spots, cx);
            if !drawn {
                hook(PatchFrame::GivenUp, self, cx);
            }
            drawn
        };
        let count = spots.len();
        // The last taken out goes back first: one found inside another
        // belongs in that one's state.
        for spot in spots.into_iter().rev() {
            self.settle_spot(spot, drawn);
        }
        self.layout_engine_mut().clear();
        if found {
            self.next_frame.clear();
            self.text_system().join_frame();
        }
        if !drawn {
            cx.entities.clear_accessed();
            return false;
        }

        self.patching.versions.clear();
        self.patching.in_a_row += 1;
        self.dirty_views.clear();
        let entities = cx.entities.take_accessed();
        cx.extend_entities_accessed(self.handle, &self.invalidator, &entities);
        cx.entities.restore_accessed(entities);
        self.reset_cursor_style(cx);
        self.invalidator.set_phase(DrawPhase::None);
        hook(PatchFrame::Drawn(count), self, cx);
        true
    }

    fn find_spots(&mut self, spots: &mut SmallVec<[Spot; 2]>) -> bool {
        let notified = self.patching.notified.clone();
        let records: Option<Vec<_>> = notified
            .iter()
            .map(|view| self.patching.record(*view))
            .collect();
        let Some(records) = records else {
            return false;
        };
        let live: SmallVec<[_; 2]> = records
            .iter()
            .filter(|record| record.borrow().is_live())
            .cloned()
            .collect();
        for (view, record) in notified.into_iter().zip(records) {
            // Drawn with the one around it, which builds it as it is now.
            if !live.is_empty() && is_in_live(&record, &live) {
                continue;
            }
            let Some(spot) = self.find_spot(view, &record) else {
                return false;
            };
            let overlaps = spots.iter().any(|other| other.overlaps(&spot));
            spots.push(spot);
            if overlaps {
                return false;
            }
        }
        true
    }

    /// Draw `spots` into the next frame and put them in the last one.
    fn draw_spots(&mut self, spots: &mut [Spot], cx: &mut App) -> bool {
        let sizes = self.rendered_sizes();
        for spot in spots.iter_mut() {
            if !self.prepaint_spot(spot, cx) || !self.prepaint_fits(spot) {
                return false;
            }
        }

        // What is under the pointer is found among all hitboxes, as the
        // paint below reads it.
        let around = hit_around(&self.mouse_hit_test, spots);
        for spot in spots.iter_mut() {
            let old = spot.prepaint.start.hitboxes_index..spot.prepaint.end.hitboxes_index;
            let new = spot.new_prepaint.start.hitboxes_index..spot.new_prepaint.end.hitboxes_index;
            spot.hitboxes.clear();
            for (old, new) in self.rendered_frame.hitboxes[old]
                .iter_mut()
                .zip(&self.next_frame.hitboxes[new])
            {
                spot.hitboxes.push(new.id);
                *old = new.clone();
            }
        }
        self.mouse_hit_test = self.hit_test_at_pointer(&self.rendered_frame);
        if hit_around(&self.mouse_hit_test, spots) != around {
            return false;
        }

        self.invalidator.set_phase(DrawPhase::Paint);
        let mut fitted: SmallVec<[_; 2]> = SmallVec::new();
        let mut refit = None;
        for spot in spots.iter_mut() {
            if !self.paint_spot(spot, cx) || !self.paint_fits(spot) {
                return false;
            }
            // Where one is found in the finished lists holds until another
            // takes more or less room there.
            let fits = if spot.live && refit.is_none() {
                refit = self.scene_refits(spot);
                refit.is_some()
            } else {
                let fit = self.scene_fits(spot);
                let fits = fit.is_some();
                fitted.extend(fit);
                fits
            };
            if !fits {
                return false;
            }
        }
        // Nothing drawn from the root, and nothing put back into the last
        // frame on the way (`RetainedState::unpark`).
        let next = &self.next_frame;
        let apart = next.window_control_hitboxes.is_empty()
            && next.deferred_draws.is_empty()
            && next.tooltip_requests.is_empty()
            && next.accessed_element_states.is_empty()
            && next.scene.glass.is_empty()
            && next.focus.is_none_or(|focus| self.focus == Some(focus))
            && !next.cached_views
            && self.requested_autoscroll.is_none()
            && self.rendered_sizes() == sizes;
        if !apart {
            return false;
        }
        let scene = &mut self.rendered_frame.scene;
        scene.put(fitted, &self.next_frame.scene);
        if let Some(refit) = refit {
            scene.put_refit(refit, &mut self.next_frame.scene);
            self.scene_animation_interval
                .set(scene.animation_frame_interval());
        }
        for spot in spots {
            self.put_spot(spot);
        }
        if !self.next_frame.input_handlers.is_empty() {
            self.register_input_handler(cx);
        }
        true
    }

    fn rendered_sizes(&self) -> [usize; 5] {
        let last = &self.rendered_frame;
        [
            last.hitboxes.len(),
            last.content_masks.len(),
            last.dispatch_tree.len(),
            last.mouse_listeners.len(),
            last.scene.len(),
        ]
    }
}
