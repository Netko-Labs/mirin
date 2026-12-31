//! Views and texts that only draw, as `sumi::plain_box`es. Nodes of one look
//! share its props (`tree::Look`), and here what those come to: a wall of
//! cards works out a handful of styles, not one for each box in each phase
//! of a frame.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use sumi::{plain_box, prelude::*, AnyElement, BoxLook, Context, SharedString, Styled, Window};

use super::{interactive, keeps_length_in_scroll, record_child_bounds, render_node, styled_view};
use crate::tree::{Look, NodeId, NodeSpec, TextProps, ViewProps};
use crate::window::RootView;

/// The fewest looks kept before the ones no node has are looked for.
const KEPT: usize = 512;

/// Props and what they come to, by where the props are and what else decides
/// it. An entry holds its props, so that no others take their place in memory.
type Looks<P> = FxHashMap<(*const P, bool), (Arc<P>, Option<BoxLook>)>;

/// The looks of the boxes drawn lately.
pub(crate) struct Kept<P> {
    looks: Looks<P>,
    limit: usize,
}

impl<P> Default for Kept<P> {
    fn default() -> Self {
        Self {
            looks: FxHashMap::default(),
            limit: KEPT,
        }
    }
}

impl<P> Kept<P> {
    /// The look of `props` (`variant`: what else decides it), or none when
    /// their node is more than a box.
    fn of(
        &mut self,
        props: &Arc<P>,
        variant: bool,
        make: impl FnOnce(&P) -> Option<BoxLook>,
    ) -> Option<BoxLook> {
        let key = (Arc::as_ptr(props), variant);
        if let Some((_, look)) = self.looks.get(&key) {
            return look.clone();
        }
        if self.looks.len() >= self.limit {
            self.looks
                .retain(|_, (props, _)| Arc::strong_count(props) > 1);
            self.limit = KEPT.max(self.looks.len() * 2);
        }
        let look = make(props);
        self.looks.insert(key, (Arc::clone(props), look.clone()));
        look
    }
}

#[derive(Default)]
pub(crate) struct Boxes {
    views: Kept<ViewProps>,
    texts: Kept<TextProps>,
}

/// Whether nothing but a view's props and children decides how it is drawn,
/// and it hears nothing.
fn only_draws(props: &ViewProps) -> bool {
    !interactive(props)
        && !props.occlude
        && !props.focus_ring_shown
        && props.material.is_none()
        && props.pulse.is_none()
        && crate::motion::transition_ms(props).is_none()
}

/// Whether the platform hears of a view's role from its element
/// (`access/native.rs`); on Linux it does from the tree.
pub(super) fn says_its_role(props: &Look<ViewProps>, window: &Window) -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
        && window.is_a11y_active()
        && props.id.is_some()
        && props.access.is_some()
}

/// A view as a plain box, when it is one.
pub(super) fn view(
    props: &Look<ViewProps>,
    children: &[NodeSpec],
    view: &mut RootView,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> Option<AnyElement> {
    #[cfg(test)]
    if tests::ONLY_DIVS.get() {
        return None;
    }
    if says_its_role(props, window) {
        return None;
    }
    let keeps_length = view.keeps_length && keeps_length_in_scroll(props);
    let look = view.boxes.views.of(props.props(), keeps_length, |props| {
        only_draws(props).then(|| {
            let mut element = styled_view(props, 1.0);
            if keeps_length {
                element = element.flex_shrink_0();
            }
            BoxLook::new(element.style())
        })?
    })?;
    // Its texts' hover color follows its own hitbox (`looks.rs`).
    if props.id.is_some() && super::looks::hovers_texts(children) {
        return None;
    }
    #[cfg(test)]
    tests::BUILT.set(tests::BUILT.get() + 1);
    view.keeps_length = false;
    let texts_around = match props.id {
        Some(_) => view.text_group.take(),
        None => view.text_group.clone(),
    };
    let mut element = plain_box(look).children(
        children
            .iter()
            .map(|child| render_node(child, view, window, cx)),
    );
    view.text_group = texts_around;
    if let Some(places) = Places::of(children) {
        let (layout, events, group) = (view.layout.clone(), view.events.clone(), view.group);
        element = element.on_children_prepainted(move |bounds, _window, _cx| {
            for (at, id, watch) in &places.0 {
                record_child_bounds(&layout, &events, id, *watch, bounds[*at], group);
            }
        });
    }
    Some(element.into_any_element())
}

/// The children whose bounds are recorded: which they are, and whether they
/// watch them (`onLayout`).
pub(super) struct Places(pub(super) Vec<(usize, NodeId, bool)>);

impl Places {
    /// None when no child has an id.
    pub(super) fn of(children: &[NodeSpec]) -> Option<Self> {
        let places: Vec<_> = children
            .iter()
            .enumerate()
            .filter_map(|(at, child)| {
                let id = match child {
                    NodeSpec::View { props, .. } => props.id.clone()?,
                    NodeSpec::Embed { props } => NodeId::from(props.id.as_str()),
                    NodeSpec::Input { props } => NodeId::from(props.id.as_str()),
                    NodeSpec::Text { .. }
                    | NodeSpec::Svg { .. }
                    | NodeSpec::Image { .. }
                    | NodeSpec::Dots { .. }
                    | NodeSpec::TextGrid { .. } => return None,
                };
                Some((at, id, super::watches_layout(child)))
            })
            .collect();
        (!places.is_empty()).then_some(Self(places))
    }
}

/// A text as a plain box, when it is one: with neither tab stops of its own
/// nor a color its group's hover gives it.
pub(super) fn text(
    props: &Look<TextProps>,
    words: &str,
    view: &mut RootView,
) -> Option<AnyElement> {
    #[cfg(test)]
    if tests::ONLY_DIVS.get() {
        return None;
    }
    if props.tab_size.is_some() || (props.hover_color.is_some() && view.text_group.is_some()) {
        return None;
    }
    let look = view.boxes.texts.of(props.props(), false, |props| {
        BoxLook::new(super::styled_text(sumi::div(), props).style())
    })?;
    let words = SharedString::from(words);
    Some(plain_box(look).text(words).into_any_element())
}

#[cfg(test)]
#[path = "boxes_tests.rs"]
mod tests;
