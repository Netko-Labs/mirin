//! mirin: retained subtrees that left the frame and may come back: a
//! virtual list renders only the rows in view, so a row scrolled out is
//! asked for by nothing, and what the frame no longer asks for goes with
//! it. Scrolled back it was built, laid out, shaped and drawn from nothing,
//! where a plain scroll view, which asks for all its rows, leaves the same
//! row out (`Plan::Skip`) and copies its parked drawing back.
//!
//! The same is now done for one nothing asks for, under the same terms: it
//! may be left out (`Retained::skippable`, nothing in it takes keys or
//! focus) and its drawing could be parked. Its caller still holds the
//! entity that names it, so one whose content is gone for good goes as
//! before. Taken back, it is as one left out last frame.
//!
//! What it read may be notified meanwhile, and the window no longer tracks
//! it ([`Notices`]): it then goes, as does one whose content or what it is
//! laid out under changed. How many are kept is bounded by what may be
//! parked (`parked`'s budget): one whose drawing is dropped goes too.

use std::{
    any::TypeId,
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use collections::FxHashMap;
use smallvec::SmallVec;

use crate::{App, EntityId, GlobalElementId, Window};

use super::{RetainedState, Statics};

/// The most kept in a window, however little they draw: each holds its
/// layout nodes and its elements' states too.
const MOST: usize = 512;

/// Which subtrees set aside read an entity: told when it is notified.
#[derive(Default)]
pub(crate) struct Notices(FxHashMap<EntityId, SmallVec<[Rc<Cell<bool>>; 1]>>);

impl Notices {
    pub(crate) fn notified(&mut self, entity: EntityId) {
        for stale in self.0.remove(&entity).into_iter().flatten() {
            stale.set(true);
        }
    }

    fn forget(&mut self, entity: EntityId, stale: &Rc<Cell<bool>>) {
        if let Some(readers) = self.0.get_mut(&entity) {
            readers.retain(|reader| !Rc::ptr_eq(reader, stale));
            if readers.is_empty() {
                self.0.remove(&entity);
            }
        }
    }
}

/// Hears of the entity that names a subtree set aside, and of those it read.
struct Watch {
    /// One of them was notified since.
    stale: Rc<Cell<bool>>,
    entities: Vec<EntityId>,
    notices: Rc<RefCell<Notices>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut notices = self.notices.borrow_mut();
        for entity in &self.entities {
            notices.forget(*entity, &self.stale);
        }
    }
}

/// A subtree set aside.
struct Kept {
    state: RetainedState,
    watch: Watch,
    ticket: u64,
}

impl Kept {
    fn is_parked(&self) -> bool {
        self.state.drawn.borrow().parked.is_some()
    }
}

/// The subtrees set aside in a window, oldest first.
#[derive(Default)]
pub(crate) struct Aside {
    kept: FxHashMap<GlobalElementId, Kept>,
    queue: VecDeque<(GlobalElementId, u64)>,
    next: u64,
    /// The whole frames drawn.
    pub(super) frame: u64,
}

impl Aside {
    fn keep(&mut self, id: GlobalElementId, state: RetainedState, view: EntityId, cx: &App) {
        self.next += 1;
        let stale = Rc::new(Cell::new(false));
        let mut entities: Vec<_> = state.accessed_entities.iter().copied().collect();
        if !state.accessed_entities.contains(&view) {
            entities.push(view);
        }
        let mut notices = cx.aside_notices.borrow_mut();
        for entity in &entities {
            notices.0.entry(*entity).or_default().push(stale.clone());
        }
        drop(notices);
        self.queue.push_back((id.clone(), self.next));
        let kept = Kept {
            state,
            watch: Watch {
                stale,
                entities,
                notices: cx.aside_notices.clone(),
            },
            ticket: self.next,
        };
        self.kept.insert(id, kept);
    }

    /// Let go of the oldest whose drawings are no longer parked, and of the
    /// places in line of those taken back.
    fn evict(&mut self) {
        while let Some((id, ticket)) = self.queue.front() {
            match self.kept.get(id) {
                Some(kept) if kept.ticket == *ticket => {
                    let fits = self.kept.len() <= MOST;
                    if fits && kept.is_parked() && !kept.watch.stale.get() {
                        break;
                    }
                    self.kept.remove(id);
                }
                _ => {}
            }
            self.queue.pop_front();
        }
        if self.queue.len() > 2 * self.kept.len() + 64 {
            let kept = &self.kept;
            self.queue
                .retain(|(id, ticket)| kept.get(id).is_some_and(|kept| kept.ticket == *ticket));
        }
    }
}

impl Window {
    /// Set aside the retained subtrees last frame drew and this one did not
    /// ask for. Before this frame takes the last one's place: their drawings
    /// are taken out of it.
    pub(crate) fn set_aside_retained(&mut self, cx: &App) {
        let kind = TypeId::of::<RetainedState>();
        let accessed = &self.next_frame.accessed_element_states;
        let left: SmallVec<[_; 4]> = self
            .rendered_frame
            .element_states
            .keys()
            // One in a view drawn from its cache is moved along when the
            // frame ends.
            .filter(|key| key.1 == kind && !accessed.contains(key))
            .cloned()
            .collect();
        for key in left {
            let state = self
                .rendered_frame
                .element_states
                .remove(&key)
                .and_then(|state| state.inner.downcast::<Option<RetainedState>>().ok())
                .and_then(|state| *state);
            if let Some(mut state) = state
                && let Some(view) = state.may_return
                && cx.entities.is_held(view)
                && self.set_aside(&mut state, view)
            {
                self.retained_aside.keep(key.0, state, view, cx);
            }
        }
        self.retained_aside.evict();
        self.retained_aside.frame += 1;
    }

    /// Leave `state` out where it was drawn, as `Plan::Skip` does; whether
    /// its drawing is kept.
    fn set_aside(&mut self, state: &mut RetainedState, view: EntityId) -> bool {
        // Notified for this frame, or for the next one while this was drawn.
        let read = |entity: &EntityId| *entity == view || state.accessed_entities.contains(entity);
        if state.remake
            || state.unplaced.is_some()
            || self.dirty_views.iter().any(read)
            || self.invalidator.awaits(read)
        {
            return false;
        }
        let (bounds, place) = {
            let drawn = state.drawn.borrow();
            if !drawn.inert {
                return false;
            }
            (drawn.bounds, drawn.place)
        };
        state.settle_states();
        state.skip(bounds, place, self);
        state.drawn.borrow().parked.is_some()
    }

    /// The retained subtree `id`, when it was set aside and is still what
    /// `view` at `version` under `statics` would be.
    pub(super) fn take_retained_back(
        &mut self,
        id: &GlobalElementId,
        view: EntityId,
        version: u64,
        statics: &Statics,
    ) -> Option<RetainedState> {
        // One inside another is kept by that one.
        if self.retained_aside.kept.is_empty() || !self.element_state_scopes.is_empty() {
            return None;
        }
        let kept = self.retained_aside.kept.remove(id)?;
        let state = &kept.state;
        let returns = !kept.watch.stale.get()
            && state.may_return == Some(view)
            && state.version == version
            && state.statics == *statics;
        returns.then_some(kept.state)
    }
}
