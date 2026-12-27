//! mirin: a retained subtree drawn anew alone, over its last drawing
//! (`Window::patch_frame`, `docs/metal/patch-frame.md`): found from its
//! view without going through the elements around it, laid out as it was or
//! not at all, and drawn into the empty next frame under what it was last
//! drawn under.
// conventions: >300 lines — finding, drawing and settling one subtree share its state; split when next touched

use std::{any::TypeId, ops::Range, rc::Rc};

use crate::{
    AnyElement, App, Bounds, ContentMask, EntityId, GlobalElementId, HitboxId, PaintIndex, Pixels,
    Point, PrepaintStateIndex, TextStyle, TextStyleRefinement, Window, px,
    window::{ElementStateBox, ElementStates},
};

use super::{
    Around, Place, Record, Recorded, RetainedState, each_inside, steady::Steadiness, tell_inside,
    with_states,
};

/// The deepest a spot may be in other retained subtrees.
const DEEPEST: usize = 64;

/// A retained subtree about to be drawn over.
pub(crate) struct Spot {
    view: EntityId,
    /// The ids of the subtrees around it, outermost first, and its own.
    path: Vec<GlobalElementId>,
    /// The records of the ones around it.
    around: Vec<Record>,
    state: RetainedState,
    holder: ElementStateBox,
    /// Where its drawing is in the last frame.
    pub(crate) prepaint: Range<PrepaintStateIndex>,
    pub(crate) paint: Range<PaintIndex>,
    /// Where the new one is in the next.
    pub(crate) new_prepaint: Range<PrepaintStateIndex>,
    pub(crate) new_paint: Range<PaintIndex>,
    pub(crate) hitboxes: Vec<HitboxId>,
    node: Option<crate::DispatchNodeId>,
    bounds: Bounds<Pixels>,
    mask: ContentMask<Pixels>,
    place: Place,
    offset: Point<Pixels>,
    /// Prepainted and not painted yet, with what that recorded.
    element: Option<(AnyElement, Recorded)>,
    /// Drawn into the next frame, or begun.
    begun: bool,
    /// Takes focus, keys or text input (`Retained::live`).
    pub(crate) live: bool,
}

fn key(id: &GlobalElementId) -> (GlobalElementId, TypeId) {
    (id.clone(), TypeId::of::<RetainedState>())
}

fn state_mut(holder: &mut ElementStateBox) -> Option<&mut Option<RetainedState>> {
    holder.inner.downcast_mut::<Option<RetainedState>>()
}

/// The states that hold the one at the end of `path`, and the ones passed.
fn states_around<'a>(
    mut states: &'a mut ElementStates,
    path: &[GlobalElementId],
    passed: &mut dyn FnMut(&mut RetainedState),
) -> Option<&'a mut ElementStates> {
    for id in path.split_last()?.1 {
        let state = state_mut(states.get_mut(&key(id))?)?.as_mut()?;
        passed(state);
        states = &mut state.states;
    }
    Some(states)
}

/// `style` as what refines the default to it.
fn refinement(style: &TextStyle) -> TextStyleRefinement {
    let TextStyle {
        color,
        font_family,
        font_features,
        font_fallbacks,
        font_size,
        line_height,
        font_weight,
        font_style,
        background_color,
        underline,
        strikethrough,
        white_space,
        text_overflow,
        text_align,
        line_clamp,
    } = style.clone();
    TextStyleRefinement {
        color: Some(color),
        font_family: Some(font_family),
        font_features: Some(font_features),
        font_fallbacks,
        font_size: Some(font_size),
        line_height: Some(line_height),
        font_weight: Some(font_weight),
        font_style: Some(font_style),
        background_color,
        underline,
        strikethrough,
        white_space: Some(white_space),
        text_overflow,
        text_align: Some(text_align),
        line_clamp,
    }
}

/// Whether `record` is in another of `others`, all of them live: it is
/// drawn with that one.
pub(crate) fn is_in_live(record: &Record, others: &[Record]) -> bool {
    let mut at = record.clone();
    for _ in 0..DEEPEST {
        let around = match &at.borrow().around {
            Around::Retained(around) => around.upgrade(),
            Around::Window | Around::Unknown => None,
        };
        let Some(around) = around else {
            return false;
        };
        if others.iter().any(|other| Rc::ptr_eq(other, &around)) {
            return true;
        }
        at = around;
    }
    false
}

impl Window {
    /// The retained subtree `record` is of, when it may be drawn over where
    /// it is in the last frame. Its state is taken out of the frame until
    /// `settle_spot`.
    pub(crate) fn find_spot(&mut self, view: EntityId, record: &Record) -> Option<Spot> {
        let mut records = vec![record.clone()];
        loop {
            let outer = match &records.last()?.borrow().around {
                Around::Window => break,
                Around::Retained(around) => around.upgrade()?,
                Around::Unknown => return None,
            };
            if records.len() == DEEPEST {
                return None;
            }
            records.push(outer);
        }
        records.reverse();
        let mut path = Vec::with_capacity(records.len());
        for record in &records {
            let mut drawn = record.borrow_mut();
            // Its ranges are right once the ones around it have told it.
            tell_inside(&mut drawn);
            if drawn.prepaint.is_none() || drawn.paint.is_none() {
                return None;
            }
            path.push(drawn.id.clone()?);
        }

        let drawn = record.borrow();
        let (prepaint, paint) = (drawn.prepaint.clone()?, drawn.paint.clone()?);
        let (mask, place, recorded) = (drawn.mask?, drawn.place?, drawn.recorded?);
        let alone = prepaint.start.tooltips_index == prepaint.end.tooltips_index
            && prepaint.start.deferred_draws_index == prepaint.end.deferred_draws_index
            && prepaint.start.accessed_element_states_index
                == prepaint.end.accessed_element_states_index
            && paint.start.accessed_element_states_index == paint.end.accessed_element_states_index
            && prepaint.start.dispatch_tree_index > 0;
        let live = drawn.live;
        // One that is not live takes nothing, so has no input handler.
        let takes_as_kept = match live {
            true => !recorded.held,
            false => drawn.inert && !recorded.pinned,
        };
        if !alone
            || !takes_as_kept
            || (recorded.offset_inside && !live)
            || !self.prepaint_range_valid(&prepaint)
            || !self.paint_range_valid(&paint)
        {
            return None;
        }
        let bounds = drawn.bounds;
        let scale = self.scale_factor();
        let offset = match live {
            true => drawn.offset,
            false => place.offset.map(|along| px(along / scale)),
        };
        drop(drawn);

        let hitboxes = self.rendered_frame.hitboxes
            [prepaint.start.hitboxes_index..prepaint.end.hitboxes_index]
            .iter()
            .map(|hitbox| hitbox.id)
            .collect();
        let mut settled = true;
        let mut outer_root = None;
        let own = key(path.last()?);
        let states = states_around(
            &mut self.rendered_frame.element_states,
            &path,
            &mut |state| {
                outer_root.get_or_insert(state.root);
                settled &= state.drawing.is_none() && !state.remake;
            },
        )?;
        let mut holder = states.remove(&own)?;
        let state = state_mut(&mut holder)?.take()?;
        let fits = settled
            && state.patch.is_some()
            && Rc::ptr_eq(&state.drawn, record)
            && !state.remake
            && state.drawing.is_none()
            && state.statics.scale_factor == self.scale_factor()
            && state.statics.image_caches == 0;
        let outer = records[0].clone();
        records.pop();
        let spot = Spot {
            view,
            path,
            around: records,
            prepaint,
            paint,
            new_prepaint: Default::default(),
            new_paint: Default::default(),
            hitboxes,
            node: None,
            bounds,
            mask,
            place,
            offset,
            element: None,
            begun: false,
            live,
            state,
            holder,
        };
        let outer_root = outer_root.unwrap_or(spot.state.root);
        // A live one was drawn where it is in the last whole frame, or by the
        // one around it since: nothing is copied from elsewhere.
        if fits && (live || self.spot_is_in_place(&spot, &outer, outer_root)) {
            Some(spot)
        } else {
            self.settle_spot(spot, false);
            None
        }
    }

    /// Whether the spot is laid out where it was drawn, as found from the
    /// outermost subtree around it (`outer`, whose root is `outer_root`).
    fn spot_is_in_place(
        &mut self,
        spot: &Spot,
        outer: &Record,
        outer_root: crate::LayoutId,
    ) -> bool {
        let scale = self.scale_factor();
        let (outer_bounds, outer_place) = {
            let drawn = outer.borrow();
            (drawn.bounds, drawn.place)
        };
        let Some(outer_place) = outer_place else {
            return false;
        };
        let device = outer_bounds.origin.map(|along| (along.0 * scale).round());
        let rounded = device - outer_place.offset;
        let root = spot.state.root;
        if !self
            .layout_engine_mut()
            .seed(outer_root, root, outer_place.layout, rounded, scale)
        {
            return false;
        }
        self.element_offset_stack.push(spot.offset);
        // As in a frame that draws the ones around it too, where each is
        // recorded: how exactly its origin is summed is noted on the way.
        self.layout_engine_mut().steadiness = Some(Steadiness::default());
        let bounds = self.layout_bounds(root);
        self.layout_engine_mut().steadiness = None;
        let place = Place::of(root, self);
        self.element_offset_stack.pop();
        // The place of one moved inside another may be off by what `f32`
        // lost (`plan::whole_move`), which its drawing was found to bear.
        const SLACK: f32 = 1. / 64.;
        bounds == spot.bounds
            && place.is_some_and(|place| {
                let off = place.layout - spot.place.layout;
                place.node == spot.place.node
                    && place.offset == spot.place.offset
                    && off.x.abs() <= SLACK
                    && off.y.abs() <= SLACK
            })
    }

    /// Run `f` under what the spot was last drawn under.
    fn within_spot<R>(
        &mut self,
        spot: &mut Spot,
        opacity: u32,
        f: impl FnOnce(&mut Spot, &mut Window) -> R,
    ) -> R {
        if let Some(id) = spot.path.last() {
            for element in id.iter() {
                self.element_id_stack.push(element.clone());
            }
        }
        self.text_style_stack
            .push(refinement(&spot.state.statics.text_style));
        self.content_mask_stack.push(spot.mask);
        self.element_offset_stack.push(spot.offset);
        self.rendered_entity_stack.push(spot.view);
        let outer_opacity = std::mem::replace(&mut self.element_opacity, f32::from_bits(opacity));
        let rem_size = spot.state.statics.rem_size;
        let result = self.with_rem_size(Some(rem_size), |window| f(spot, window));
        self.element_opacity = outer_opacity;
        self.rendered_entity_stack.pop();
        self.element_offset_stack.pop();
        self.content_mask_stack.pop();
        self.text_style_stack.pop();
        self.element_id_stack.clear();
        result
    }

    /// Build and prepaint the spot into the next frame. Whether it could be:
    /// its elements are laid out as the ones it was last drawn with.
    pub(crate) fn prepaint_spot(&mut self, spot: &mut Spot, cx: &mut App) -> bool {
        let laid_out_under = spot.state.statics.opacity;
        let element = self.within_spot(spot, laid_out_under, |spot, window| {
            if window.text_style() != spot.state.statics.text_style {
                return None;
            }
            let build = spot.state.patch.clone()?;
            let prev = std::mem::take(&mut spot.state.states);
            let (element, drawing) = with_states(prev, window, |window| {
                cx.unattributed_accesses(|cx| match spot.live {
                    true => spot.state.build_in_place(&build, spot.view, window, cx),
                    false => spot.state.bind(&build, spot.view, true, window, cx),
                })
            });
            spot.state.drawing = Some(drawing);
            element.filter(|_| !spot.live || window.seed_spot(spot))
        });
        let Some(mut element) = element else {
            return false;
        };
        let opacity = spot.state.opacity;
        self.within_spot(spot, opacity, |spot, window| {
            spot.begun = true;
            // It stands for the element around the spot's (`Drawable`).
            spot.node = Some(window.next_frame.dispatch_tree.push_node());
            window.set_view_id(spot.view);
            let (bounds, mask, place) = (spot.bounds, spot.mask, Some(spot.place));
            let recorded = spot
                .state
                .prepaint_anew(&mut element, bounds, mask, place, window, cx);
            window.next_frame.dispatch_tree.pop_node();
            spot.new_prepaint = spot
                .state
                .drawn
                .borrow()
                .prepaint
                .clone()
                .unwrap_or_default();
            spot.element = Some((element, recorded));
        });
        true
    }

    /// The new root of a live spot is where the last one was.
    fn seed_spot(&mut self, spot: &Spot) -> bool {
        let scale = self.scale_factor();
        let device = spot.bounds.origin.map(|along| (along.0 * scale).round());
        let (root, rounded) = (spot.state.root, device - spot.place.offset);
        self.layout_engine_mut()
            .seed(root, root, spot.place.layout, rounded, scale)
    }

    /// Paint what `prepaint_spot` prepainted. Whether it may still stand
    /// alone.
    pub(crate) fn paint_spot(&mut self, spot: &mut Spot, cx: &mut App) -> bool {
        let Some(((mut element, recorded), node)) = spot.element.take().zip(spot.node) else {
            return false;
        };
        let opacity = spot.state.opacity;
        self.within_spot(spot, opacity, |spot, window| {
            window.next_frame.dispatch_tree.set_active_node(node);
            let start = window.paint_index();
            spot.state.paint_anew(&mut element, recorded, window, cx);
            window.next_frame.dispatch_tree.pop_node();
            // As many operations as there were, the last of them idle.
            let had = spot.paint.end.scene_index - spot.paint.start.scene_index;
            let has = window.next_frame.scene.len() - start.scene_index;
            if spot.live && has < had {
                window.next_frame.scene.leave_room(had - has);
            }
            spot.new_paint = start..window.paint_index();
            let inert = window.drawing_is_inert(&spot.new_prepaint, &spot.new_paint);
            let mut drawn = spot.state.drawn.borrow_mut();
            let recorded = drawn.recorded;
            let extent = recorded.and_then(|recorded| recorded.extent);
            drawn.pointed = window.hovered_in(&spot.new_prepaint, extent);
            let live = spot.live;
            drawn.inert = inert;
            recorded.is_some_and(|recorded| match live {
                true => !recorded.held,
                false => inert && !recorded.pinned && !recorded.offset_inside,
            })
        })
    }

    /// Put the spot's state back in the last frame. `over`: its new drawing
    /// took the place of the old one there; otherwise it has none, nor do
    /// the subtrees inside, and a whole frame is to draw it.
    pub(crate) fn settle_spot(&mut self, mut spot: Spot, over: bool) {
        let pointer = self.mouse_position();
        if over {
            let mut drawn = spot.state.drawn.borrow_mut();
            // What is inside is still where it was in the next frame's lists.
            drawn.forget_carried();
            drawn.carry_from(&spot.new_prepaint.start, &spot.new_paint.start);
            drawn.prepaint = Some(spot.prepaint.clone());
            drawn.paint = Some(spot.paint.clone());
            drawn.pointer = pointer;
        } else if spot.begun {
            let mut drawn = spot.state.drawn.borrow_mut();
            drawn.prepaint = None;
            drawn.paint = None;
            drawn.forget_carried();
            each_inside(&drawn.nested, &mut |inside| {
                inside.prepaint = None;
                inside.paint = None;
                inside.forget_carried();
            });
        }
        let recorded = spot.state.drawn.borrow().recorded;
        let accessed = over.then(|| spot.state.accessed_entities.clone());
        if over {
            spot.state.version = self.patching.version(spot.view, spot.state.version);
        }
        let patching = &self.patching;
        let states = states_around(
            &mut self.rendered_frame.element_states,
            &spot.path,
            &mut |around| {
                let Some(accessed) = &accessed else {
                    return;
                };
                around.version = patching.version(around.view, around.version);
                around.accessed_entities.extend(accessed.iter().copied());
                let mut drawn = around.drawn.borrow_mut();
                // What it draws is what it would with the pointer here.
                drawn.pointer = pointer;
                if let (Some(around), Some(inside)) = (&mut drawn.recorded, &recorded) {
                    around.absorb(inside);
                }
            },
        );
        if let Some(states) = states
            && let Some(id) = spot.path.last()
        {
            if !over {
                spot.state.settle_states();
            }
            let mut holder = spot.holder;
            if let Some(slot) = state_mut(&mut holder) {
                *slot = Some(spot.state);
            }
            states.insert(key(id), holder);
        }
        if over {
            self.repoint(&spot.around);
        }
    }

    /// The hitboxes of a spot took the place of others in the drawings around
    /// it, which know theirs that are hovered.
    fn repoint(&self, around: &[Record]) {
        for record in around {
            let mut drawn = record.borrow_mut();
            let extent = drawn.recorded.and_then(|recorded| recorded.extent);
            if let Some(range) = &drawn.prepaint {
                let pointed = self.hovered_of(&self.rendered_frame, range, extent);
                drawn.pointed = pointed;
            }
        }
    }
}

impl Spot {
    /// Whether one of the two is the other or in it.
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        let within = |inner: &Self, outer: &Self| {
            outer
                .path
                .last()
                .is_some_and(|outer| inner.path.contains(outer))
        };
        within(self, other) || within(other, self)
    }
}
