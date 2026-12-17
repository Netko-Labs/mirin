//! Where the keyboard goes next, from the element tree alone: the Tab order
//! (fields and `focusable` views in document order, a `focusGroup` as one
//! stop, only what is inside the shown `focusTrap`), the arrows inside a
//! group, and which `onWindowKey` view hears the keys no control takes.
//! Pure, so the rules are tested without a window.

use std::collections::HashMap;

use crate::tree::{parse_color, NodeSpec};

/// The ring's color when no view on the way up names one.
pub(crate) const DEFAULT_RING: u32 = 0x3b82_f6ff;

/// One place the keyboard can go.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stop {
    pub id: String,
    /// A text field (it shows focus with its own border, not a ring).
    pub field: bool,
    /// The nearest `focusGroup` around it (fields never join one).
    pub group: Option<String>,
    /// The innermost `focusTrap` around it.
    pub trap: Option<String>,
    /// Said to be selected or checked (`access`): where Tab enters its group.
    pub selected: bool,
    /// The ring's color (`0xRRGGBBAA`).
    pub ring: u32,
    /// The band just inside the ring (`focusRingGapColor`), if any.
    pub gap: Option<u32>,
    /// It hears when it takes the keyboard or lets it go (`onFocusChange`).
    pub reports: bool,
}

/// The tree's focus facts, in document order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Order {
    pub stops: Vec<Stop>,
    /// Groups whose selection follows the arrows (`selectsOnFocus`).
    pub selecting: Vec<String>,
    /// Every `focusTrap` view; the last one holds Tab.
    pub traps: Vec<String>,
    /// Every `onWindowKey` view; the last one hears the keys.
    pub window_keys: Vec<String>,
    /// Views that show the ring now (`focusRingShown`), with its color and gap.
    pub shown: Vec<(String, u32, Option<u32>)>,
}

#[derive(Clone, Copy)]
struct Context<'a> {
    group: Option<&'a str>,
    trap: Option<&'a str>,
    ring: u32,
    gap: Option<u32>,
}

impl Order {
    pub(crate) fn of(tree: &NodeSpec) -> Self {
        let mut order = Order::default();
        let context = Context {
            group: None,
            trap: None,
            ring: DEFAULT_RING,
            gap: None,
        };
        order.walk(tree, context);
        order
    }

    fn walk<'a>(&mut self, node: &'a NodeSpec, context: Context<'a>) {
        match node {
            NodeSpec::View { props, children } => {
                let mut inner = context;
                if let Some(ring) = props.focus_ring_color.as_deref().and_then(parse_color) {
                    inner.ring = ring;
                }
                if let Some(gap) = props.focus_ring_gap_color.as_deref().and_then(parse_color) {
                    inner.gap = Some(gap);
                }
                if let Some(id) = props.id.as_deref() {
                    if props.focus_ring_shown {
                        self.shown.push((id.to_owned(), inner.ring, inner.gap));
                    }
                    if props.focusable {
                        let access = props.access.as_ref();
                        let selected = access.is_some_and(|access| {
                            access.selected == Some(true)
                                || access.checked.is_some_and(|checked| checked.is_on())
                        });
                        self.stops.push(Stop {
                            id: id.to_owned(),
                            field: false,
                            group: context.group.map(str::to_owned),
                            trap: context.trap.map(str::to_owned),
                            selected,
                            ring: inner.ring,
                            gap: inner.gap,
                            reports: props.on_focus_change,
                        });
                    }
                    if props.focus_group {
                        inner.group = Some(id);
                        if props.selects_on_focus {
                            self.selecting.push(id.to_owned());
                        }
                    }
                    if props.focus_trap {
                        inner.trap = Some(id);
                        self.traps.push(id.to_owned());
                    }
                    if props.on_window_key {
                        self.window_keys.push(id.to_owned());
                    }
                }
                for child in children {
                    self.walk(child, inner);
                }
            }
            NodeSpec::Input { props } => self.stops.push(Stop {
                id: props.id.clone(),
                field: true,
                group: None,
                trap: context.trap.map(str::to_owned),
                selected: false,
                ring: context.ring,
                gap: context.gap,
                reports: props.on_focus_change,
            }),
            NodeSpec::Text { .. }
            | NodeSpec::Svg { .. }
            | NodeSpec::Image { .. }
            | NodeSpec::Dots { .. }
            | NodeSpec::TextGrid { .. }
            | NodeSpec::Embed { .. } => {}
        }
    }

    /// The ring's color and gap on a view that shows it now (`focusRingShown`).
    pub(crate) fn shown_look(&self, id: &str) -> Option<(u32, Option<u32>)> {
        self.shown
            .iter()
            .find(|(each, _, _)| each == id)
            .map(|(_, ring, gap)| (*ring, *gap))
    }

    pub(crate) fn stop(&self, id: &str) -> Option<&Stop> {
        self.stops.iter().find(|stop| stop.id == id)
    }

    /// The trap that holds Tab: the last one in document order.
    pub(crate) fn trap(&self) -> Option<&str> {
        self.traps.last().map(String::as_str)
    }

    /// Which of the fields asking for the keyboard as they appear
    /// (`autofocus`) takes it: one inside the shown trap before one behind
    /// it, then the first in document order, as in HTML. Never the order a
    /// map happens to list them in: a sheet's field and another new field
    /// asking at once used to race.
    pub(crate) fn autofocus<'a>(&self, asking: &[&'a str]) -> Option<&'a str> {
        let rank = |id: &str| {
            let at = self.stops.iter().position(|stop| stop.id == id);
            (!self.reachable(id), at.unwrap_or(usize::MAX))
        };
        asking.iter().copied().min_by_key(|id| rank(id))
    }

    /// The view that hears the keys no control takes.
    pub(crate) fn window_key(&self) -> Option<&str> {
        self.window_keys.last().map(String::as_str)
    }

    /// Whether `id` may have the keyboard now: inside the trap, if one is shown.
    pub(crate) fn reachable(&self, id: &str) -> bool {
        self.stop(id)
            .is_some_and(|stop| self.trap().is_none() || stop.trap.as_deref() == self.trap())
    }

    pub(crate) fn selects(&self, group: &str) -> bool {
        self.selecting.iter().any(|id| id == group)
    }

    fn reachable_stops(&self) -> impl Iterator<Item = &Stop> {
        let trap = self.trap();
        self.stops
            .iter()
            .filter(move |stop| trap.is_none() || stop.trap.as_deref() == trap)
    }

    /// Where Tab (`back`: Shift+Tab) goes from `from` (none: the window
    /// itself has the keyboard). A group is one stop, entered at the member
    /// that last had the keyboard (`last`), else its selected one, else its
    /// first. Wraps around; None when nothing can take the keyboard.
    pub(crate) fn tab(
        &self,
        from: Option<&str>,
        back: bool,
        last: &HashMap<String, String>,
    ) -> Option<String> {
        // One entry per stop: a field or view, or a whole group (at its first member).
        let mut tabs: Vec<&Stop> = Vec::new();
        for stop in self.reachable_stops() {
            let joined = stop
                .group
                .as_ref()
                .is_some_and(|group| tabs.iter().any(|seen| seen.group.as_ref() == Some(group)));
            if !joined {
                tabs.push(stop);
            }
        }
        if tabs.is_empty() {
            return None;
        }
        let current = from.and_then(|id| self.stop(id)).and_then(|stop| {
            tabs.iter().position(|tab| match (&stop.group, &tab.group) {
                (Some(group), Some(other)) => group == other,
                _ => tab.id == stop.id,
            })
        });
        let len = tabs.len();
        let next = match (current, back) {
            (None, false) => 0,
            (None, true) => len - 1,
            (Some(at), false) => (at + 1) % len,
            (Some(at), true) => (at + len - 1) % len,
        };
        let tab = tabs[next];
        let Some(group) = tab.group.as_deref() else {
            return Some(tab.id.clone());
        };
        let members: Vec<&Stop> = self
            .reachable_stops()
            .filter(|stop| stop.group.as_deref() == Some(group))
            .collect();
        let remembered = last
            .get(group)
            .and_then(|id| members.iter().find(|stop| &stop.id == id));
        let chosen = remembered
            .or_else(|| members.iter().find(|stop| stop.selected))
            .unwrap_or(&tab);
        Some(chosen.id.clone())
    }

    /// The group member an arrow moves to from `from` (`step` -1 or +1),
    /// stopping at the ends; None when `from` is in no group or at an end.
    pub(crate) fn arrow(&self, from: &str, step: isize) -> Option<String> {
        let group = self.stop(from)?.group.as_deref()?;
        let members: Vec<&Stop> = self
            .reachable_stops()
            .filter(|stop| stop.group.as_deref() == Some(group))
            .collect();
        let at = members.iter().position(|stop| stop.id == from)?;
        let next = at.checked_add_signed(step)?;
        members.get(next).map(|stop| stop.id.clone())
    }

    /// The first (`last` false: Home) or last (End) member of the group
    /// `from` is in; None when `from` is in no group or is that member
    /// already (nothing moves, nothing is pressed).
    pub(crate) fn group_end(&self, from: &str, last: bool) -> Option<String> {
        let group = self.stop(from)?.group.as_deref()?;
        let mut members = self
            .reachable_stops()
            .filter(|stop| stop.group.as_deref() == Some(group));
        let end = if last { members.last() } else { members.next() }?;
        (end.id != from).then(|| end.id.clone())
    }
}

#[cfg(test)]
mod tests;
