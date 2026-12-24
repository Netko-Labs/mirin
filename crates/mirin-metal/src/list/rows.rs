//! Recognize a vertical list, including padding-only wrappers.

use crate::retain::pure_view;
use crate::tree::{Align, Direction, Look, NodeSpec, ViewProps};

/// Lists shorter than this render as plain scroll views.
const MIN_ROWS: usize = 64;

/// Padding around the rows (summed over the container and any wrappers) and
/// the gap between them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Spacing {
    pub(super) gap: f32,
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) top: f32,
    pub(super) bottom: f32,
}

impl Spacing {
    /// Add a view's padding; per side wins over axis, axis over all, as in
    /// `render.rs`.
    fn add_padding(&mut self, props: &ViewProps) {
        self.left += props
            .padding_left
            .or(props.padding_x)
            .unwrap_or(props.padding);
        self.right += props
            .padding_right
            .or(props.padding_x)
            .unwrap_or(props.padding);
        self.top += props
            .padding_top
            .or(props.padding_y)
            .unwrap_or(props.padding);
        self.bottom += props
            .padding_bottom
            .or(props.padding_y)
            .unwrap_or(props.padding);
    }
}

/// How deep to look through layout-only wrappers for the rows
/// (`ScrollArea` viewport → app wrapper → rows).
pub(crate) const MAX_WRAPPERS: usize = 4;

/// The rows a view would virtualize, if it qualifies. Only vertical scroll
/// views whose rows are a plain stack (full-width rows, top to bottom, no
/// wrapping or cross-axis alignment) qualify, so the list lays rows out as
/// the view would. Rows may sit inside layout-only wrappers, like
/// `<ScrollArea><div className="p-4">{rows}</div></ScrollArea>`.
pub(super) fn find_rows<'a>(
    props: &Look<ViewProps>,
    children: &'a [NodeSpec],
) -> Option<(&'a [NodeSpec], Spacing, usize)> {
    if !props.scroll
        || props.scroll_x
        || props.id.is_none()
        || props.on_press
        || props.on_hover
        || props.on_pointer
        || props.on_context_menu
        || props.on_key_down
        || props.on_wheel
        || props.drag_files.is_some()
        || props.hover_background.is_some()
    {
        return None;
    }
    let mut spacing = Spacing::default();
    spacing.add_padding(props);
    let mut level = props;
    let mut rows = children;
    for depth in 0..=MAX_WRAPPERS {
        if !stacks_rows(level) {
            return None;
        }
        spacing.gap = level.gap;
        if rows.len() >= MIN_ROWS {
            return Some((rows, spacing, depth));
        }
        let [NodeSpec::View {
            props: wrapper,
            children,
        }] = rows
        else {
            return None;
        };
        if !layout_only(wrapper) {
            return None;
        }
        spacing.add_padding(wrapper);
        level = wrapper;
        rows = children;
    }
    None
}

/// Whether a view lays its children out as a plain top-to-bottom stack.
fn stacks_rows(props: &ViewProps) -> bool {
    props.direction == Direction::Column
        && !props.wrap
        && !props.center
        && props.justify.is_none()
        && matches!(props.align, None | Some(Align::Stretch))
}

/// A wrapper that only arranges its children: no appearance, size, or
/// interaction of its own, so dropping its element changes nothing visible.
fn layout_only(props: &ViewProps) -> bool {
    if props.on_layout || !stacks_rows(props) {
        return false;
    }
    let bare = ViewProps {
        gap: 0.0,
        padding: 0.0,
        padding_x: None,
        padding_y: None,
        padding_top: None,
        padding_bottom: None,
        padding_left: None,
        padding_right: None,
        flex: 0.0,
        grow: 0.0,
        shrink: None,
        ..ViewProps::clone(props)
    };
    bare == ViewProps::default()
}

/// Whether a view renders as a virtualized list.
pub(crate) fn virtualizes(props: &Look<ViewProps>, children: &[NodeSpec]) -> bool {
    find_rows(props, children).is_some()
}

/// A set can turn an ordinary scroll view into a list by removing, for
/// example, the background on its only child's wrapper. This also applies
/// when there are no lists yet, so a generation check alone is insufficient.
pub(crate) fn might_wrap_rows(root: &NodeSpec, path: &[usize]) -> bool {
    if path.last() != Some(&0) {
        return false;
    }
    let mut node = root;
    let mut below_scroll = None;
    for (depth, &at) in path.iter().enumerate() {
        let NodeSpec::View { props, children } = node else {
            return false;
        };
        if children.len() != 1 {
            below_scroll = None;
        } else if props.scroll {
            below_scroll = Some(depth);
        }
        node = &children[at];
    }
    below_scroll.is_some_and(|depth| path.len() - depth <= MAX_WRAPPERS)
}

/// Whether building a row does nothing but show it. An image starts to load
/// as its row is built, ahead of the view, and a field or a view with state of
/// its own gets it then.
pub(super) fn only_shows(node: &NodeSpec) -> bool {
    match node {
        NodeSpec::View { props, children } => {
            pure_view(props, children) && children.iter().all(only_shows)
        }
        NodeSpec::Text { .. }
        | NodeSpec::TextGrid { .. }
        | NodeSpec::Dots { .. }
        | NodeSpec::Svg { .. } => true,
        _ => false,
    }
}

pub(super) fn children(node: &NodeSpec) -> &[NodeSpec] {
    match node {
        NodeSpec::View { children, .. } => children,
        _ => &[],
    }
}
