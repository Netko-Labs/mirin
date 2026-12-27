//! Tree → GPUI elements: turn a parsed `NodeSpec` into GPUI's element tree.
//! Per-frame mapping; layout/appearance state lives in the driver, exactly like
//! React Native's shadow tree → native views step. The one renderer-owned piece
//! of state is the editing buffer of `input` nodes (`window::InputState`).

use std::sync::{mpsc, Mutex, OnceLock};

use sumi::{
    div, prelude::*, px, relative, rgba, AlignItems, AnyElement, App, ClickEvent, Context, Div,
    ElementId, FontWeight, HitboxBehavior, HoverListenerMode, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseUpEvent, ScrollDelta, SharedString, Stateful, StyledText, Window,
};

use crate::edges::{apply_box_edges, shadow_preset};
use crate::input::render_input;
use crate::media::{render_image, render_svg};
use crate::press::DragAction;
use crate::tree::{
    parse_color, Align, Cursor, Direction, Justify, Look, NodeSpec, TextAlign, TextProps,
    ViewProps, Weight,
};
use crate::window::RootView;

/// What a view's hitbox does to the views painted under it. An `occlude`
/// view takes every pointer event over it, the wheel included: a wheel over
/// an open menu, a sheet, or a popover scrolls that (or nothing), never the
/// page beneath, which GPUI's `block_mouse_except_scroll` would still let
/// scroll. Views inside it are painted over it, so a list in the menu still
/// scrolls.
pub(crate) fn hitbox_behavior(props: &ViewProps) -> HitboxBehavior {
    if props.occlude {
        HitboxBehavior::BlockMouse
    } else {
        HitboxBehavior::Normal
    }
}

mod boxes;
mod looks;

pub(crate) use boxes::Boxes;
pub use looks::STATE_LOOKS_MARKER;

/// Render one node (and its subtree) into a GPUI element.
pub(crate) fn render_node(
    node: &NodeSpec,
    view: &mut RootView,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    match node {
        // The platform adapter needs a complete tree for every active frame.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        NodeSpec::View { props, children } if window.is_a11y_active() => {
            render_view(props, children, view, window, cx)
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        NodeSpec::Text { props, words } if window.is_a11y_active() && props.id.is_some() => {
            let id = props.id.as_ref().unwrap();
            let mut label = render_text(props, words)
                .id(ElementId::Name(id.to_string().into()))
                .role(sumi::Role::Label)
                .aria_value(words.to_string());
            if let (Some(color), Some(group)) = (
                props.hover_color.as_deref().and_then(parse_color),
                view.text_group.as_ref(),
            ) {
                label =
                    label.group_hover(group.clone(), move |style| style.text_color(rgba(color)));
            }
            label.into_any_element()
        }
        NodeSpec::View { props, children } => {
            view.boundaries.bring(props, children, &view.tree, cx);
            match crate::retain::boundary(props, view, cx) {
                // A subtree kept across frames, built only when it changed (retain.rs).
                Some(element) => element,
                None => render_view(props, children, view, window, cx),
            }
        }
        NodeSpec::Text { props, words } => match boxes::text(props, words, view) {
            Some(element) => element,
            None => looks::text_hover(render_text(props, words), props, view.text_group.as_ref()),
        },
        NodeSpec::Input { props } => render_input(props, view, window, cx),
        NodeSpec::Svg { props } => render_svg(props),
        NodeSpec::Image { props } => render_image(props, view),
        NodeSpec::Dots { props } => crate::dots::render_dots(props),
        NodeSpec::TextGrid { props } => crate::text_grid::render_text_grid(props, &mut view.grid),
        NodeSpec::Embed { props } => crate::embed::render_embed(props, view, cx),
    }
}

/// A `div` carrying every layout and appearance prop of a view (not its
/// children, identity, or interaction). `background` is left out where the
/// compositor fills the view with its material (`glass.rs`).
fn styled_view(props: &ViewProps, background_alpha: f32) -> Div {
    let mut element = div();
    element = match props.direction {
        Direction::Column => element.flex().flex_col(),
        Direction::Row => element.flex().flex_row(),
    };
    if props.gap > 0.0 {
        element = element.gap(px(props.gap));
    }
    if props.padding > 0.0 {
        element = element.p(px(props.padding));
    }
    if let Some(padding) = props.padding_x {
        element = element.px(px(padding));
    }
    if let Some(padding) = props.padding_y {
        element = element.py(px(padding));
    }
    // Flex first: it zeroes the minimum size (so flex items can shrink below
    // their content), and explicit `minWidth`/`minHeight` below must win.
    if props.flex > 0.0 {
        element = flex_from_zero(element, props.flex);
    } else if props.grow > 0.0 {
        element.style().flex_grow = Some(props.grow);
        element = element.min_w(px(0.0)).min_h(px(0.0));
    }
    if let Some(width) = props.width {
        element = element.w(px(width));
    }
    if let Some(height) = props.height {
        element = element.h(px(height));
    }
    if let Some(width) = props.min_width {
        element = element.min_w(px(width));
    }
    if let Some(height) = props.min_height {
        element = element.min_h(px(height));
    }
    if let Some(width) = props.max_width {
        element = element.max_w(px(width));
    }
    if let Some(height) = props.max_height {
        element = element.max_h(px(height));
    }
    if props.relative {
        element = element.relative();
    }
    if props.absolute {
        element = element.absolute();
    }
    // Offsets place an absolute view against its anchor and shift any other
    // from where the layout put it (as React Native and CSS do), which is
    // what a view sliding or rising in place animates.
    if let Some(top) = props.top {
        element = element.top(px(top));
    }
    if let Some(left) = props.left {
        element = element.left(px(left));
    }
    if let Some(right) = props.right {
        element = element.right(px(right));
    }
    if let Some(bottom) = props.bottom {
        element = element.bottom(px(bottom));
    }
    if props.shrink == Some(false) {
        element = element.flex_shrink_0();
    }
    if let Some(fraction) = props.width_percent {
        element = element.w(relative(fraction));
    }
    if let Some(fraction) = props.height_percent {
        element = element.h(relative(fraction));
    }
    if let Some(ratio) = props.aspect_ratio {
        element.style().aspect_ratio = Some(ratio);
    }
    if props.wrap {
        element = element.flex_wrap();
    }
    if let Some(align) = props.align_self {
        element.style().align_self = Some(match align {
            Align::Start => AlignItems::FlexStart,
            Align::Center => AlignItems::Center,
            Align::End => AlignItems::FlexEnd,
            Align::Stretch => AlignItems::Stretch,
            Align::Baseline => AlignItems::Baseline,
        });
    }
    if hitbox_behavior(props) == HitboxBehavior::BlockMouse {
        element = element.occlude();
    }
    if props.fill {
        element = element.size_full();
    }
    if props.center {
        element = element.items_center().justify_center();
    }
    element = match props.align {
        Some(Align::Start) => element.items_start(),
        Some(Align::Center) => element.items_center(),
        Some(Align::End) => element.items_end(),
        Some(Align::Baseline) => element.items_baseline(),
        Some(Align::Stretch) | None => element,
    };
    element = match props.justify {
        Some(Justify::Start) => element.justify_start(),
        Some(Justify::Center) => element.justify_center(),
        Some(Justify::End) => element.justify_end(),
        Some(Justify::Between) => element.justify_between(),
        None => element,
    };
    if let Some(color) = props
        .background
        .as_deref()
        .filter(|_| background_alpha > 0.0)
        .and_then(parse_color)
    {
        let mut fill = rgba(color);
        fill.a *= background_alpha;
        element = element.bg(fill);
    }
    if props.corner_radius > 0.0 {
        element = element.rounded(px(props.corner_radius));
    }
    if props.border_width >= 2.0 {
        element = element.border_2();
    } else if props.border_width >= 1.0 {
        element = element.border_1();
    }
    apply_box_edges(&mut element, props);
    crate::grid::apply_grid(&mut element, props);
    if let Some(color) = props.border_color.as_deref().and_then(parse_color) {
        element = element.border_color(rgba(color));
    }
    if let Some(shadow) = props.shadow.as_deref() {
        element.style().box_shadow = Some(shadow_preset(shadow));
    }
    if props.clip {
        element = element.overflow_hidden();
    }
    if let Some(opacity) = props.opacity {
        element = element.opacity(opacity);
    }
    element
}

/// A moving view's offsets and opacity, as drawn this frame (`motion.rs`).
fn place_view(mut element: Div, place: &crate::motion::Place) -> Div {
    if let Some(top) = place.top {
        element = element.top(px(top));
    }
    if let Some(left) = place.left {
        element = element.left(px(left));
    }
    if let Some(right) = place.right {
        element = element.right(px(right));
    }
    if let Some(bottom) = place.bottom {
        element = element.bottom(px(bottom));
    }
    element.opacity(place.opacity)
}

pub(crate) fn render_view(
    props: &Look<ViewProps>,
    children: &[NodeSpec],
    view: &mut RootView,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let element = render_view_content(props, children, view, window, cx);
    match (props.id.as_deref(), crate::height::transition_ms(props)) {
        (Some(id), Some(ms)) => crate::height::clip(element, id, ms, props, &view.heights, window),
        _ => element,
    }
}

fn render_view_content(
    props: &Look<ViewProps>,
    children: &[NodeSpec],
    view: &mut RootView,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    if let Some(element) = boxes::view(props, children, view, window, cx) {
        return element;
    }
    let mut element = styled_view(props, crate::glass::background_alpha(props, window, view));
    // Where a moving view is drawn this frame: its eased offsets and opacity
    // take the place of its props' (`motion.rs`).
    let mut opacity = props.opacity;
    if let (Some(id), Some(ms)) = (props.id.as_deref(), crate::motion::transition_ms(props)) {
        let to = crate::motion::Place::of(props);
        let jump = crate::pulse::reduced();
        let (place, moving) = view.motions.place(id, to, ms, crate::check::now(), jump);
        if moving {
            window.request_animation_frame();
        }
        element = place_view(element, &place);
        opacity = Some(place.opacity);
    }
    if let Some(pulse) = &props.pulse {
        let reduce = crate::pulse::reduced();
        element = element.opacity(view.pulses.opacity(pulse, opacity, reduce));
    }
    if std::mem::take(&mut view.keeps_length) && keeps_length_in_scroll(props) {
        element = element.flex_shrink_0();
    }
    // Only with list state to draw from: a patch can make a scroll view
    // qualify (a wrapper's background dropped) before the lists are synced,
    // and a list without its state draws no rows at all.
    let has_list = props
        .id
        .as_deref()
        .is_some_and(|id| view.lists.contains_key(id));
    if has_list && crate::list::virtualizes(props, children) {
        return crate::list::render_list(element, props, view, cx);
    }
    let scrolls_along = scrolls_along_its_direction(props);
    // A scroll view's content is a group of the layout map: what is drawn in
    // it is placed in it, and a scroll moves the group alone (`layout/scroll.rs`).
    // Its marker is a child before the others, so its bounds come first.
    let around = view.group;
    let mut content = around;
    let mut markers = 0;
    if let Some((group, marker)) = crate::layout::scroll_frame(props, view) {
        element = element.child(marker);
        view.group = Some(group);
        content = Some(group);
        markers = 1;
    }
    // A material view's pane, before its children: panes are painted back
    // to front, so a pane inside it is drawn over it (`glass.rs`).
    let scroll = props
        .id
        .as_deref()
        .and_then(|id| view.scrolls.get(id))
        .cloned();
    if let Some(pane) = crate::glass::pane(props, scroll) {
        element = element.child(pane);
        markers += 1;
    }
    // The nearest view with an id is its texts' group (`looks.rs`).
    let hover_group = props
        .id
        .as_deref()
        .and_then(|id| looks::hovers_texts(children).then(|| SharedString::from(id.to_owned())));
    if let Some(group) = &hover_group {
        element = element.group(group.clone());
    }
    let texts_around = match props.id {
        Some(_) => std::mem::replace(&mut view.text_group, hover_group),
        None => view.text_group.clone(),
    };
    let mut element = element.children(children.iter().map(|child| {
        view.keeps_length = scrolls_along;
        let element = render_node(child, view, window, cx);
        view.keeps_length = false;
        element
    }));
    view.text_group = texts_around;
    view.group = around;
    if let Some(places) = boxes::Places::of(children) {
        let layout = view.layout.clone();
        let events = view.events.clone();
        element = element.on_children_prepainted(move |bounds, _window, _cx| {
            for (at, id, watch) in &places.0 {
                let bounds = bounds[markers + at];
                record_child_bounds(&layout, &events, id, *watch, bounds, content);
            }
        });
    }

    // A surface with its own keyboard says where it is: the ring, now (`focus/`).
    if props.focus_ring_shown {
        if let Some(ring) = props
            .id
            .as_deref()
            .and_then(|id| crate::focus::shown_ring(id, props, view, window))
        {
            element = element.child(ring);
        }
    }
    // Interaction and scrolling need a stable element id. A view without
    // them gets none: GPUI keeps element state per id'd element, carried
    // from frame to frame, which large trees pay for on every frame.
    let interactive = interactive(props);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let interactive =
        interactive || (window.is_a11y_active() && props.id.is_some() && props.access.is_some());
    let Some(id) = props.id.as_deref().filter(|_| interactive) else {
        if interactive {
            eprintln!(
                "[mirin-metal] onPress/dragRegion/scroll/hover and pressed looks require an id; ignoring"
            );
        }
        return element.into_any_element();
    };
    let node_id: SharedString = id.to_string().into();
    let mut element: Stateful<Div> = element.id(ElementId::Name(node_id.clone()));
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if window.is_a11y_active() {
        element = crate::access::native::view(element, props, id, cx);
    }
    if props.focusable {
        element = crate::focus::track(element, id, props, view, window);
    }
    if props.scroll {
        element = element.overflow_y_scroll();
    }
    if props.scroll_x {
        element = element.overflow_x_scroll();
    }
    if props.scroll || props.scroll_x {
        let handle = view.scrolls.entry(id.to_string()).or_default().clone();
        element = element.track_scroll(&handle);
        let activity = view
            .scroll_activity
            .entry(id.to_string())
            .or_default()
            .clone();
        let reporter = crate::scroll::Reporter::of(id, props, view);
        // Last, so its hit area is over the content's.
        element = element.child(crate::scrollbar::bars_for(
            crate::scrollbar::Scrolled::View {
                handle,
                across: props.scroll_x,
                down: props.scroll,
            },
            activity,
            reporter,
        ));
    }
    element = looks::apply(element, props);
    if props.on_hover {
        let events = view.events.clone();
        let hover_id = node_id.clone();
        // Only the pointer moves the hover, as CSS's `:hover`: GPUI's default
        // counts a key as the pointer leaving until it moves again, so typing
        // in a panel that stays while hovered (a sidebar floating out) put it
        // away.
        element = element
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(move |hovered: &bool, _window: &mut Window, _cx: &mut App| {
                events.hover(hover_id.as_ref(), *hovered);
            });
    }
    if props.keeps_focus {
        // Capture listeners run back to front, the window's own last
        // (`pointer.rs`): it reads this before it moves the keyboard.
        element = element.capture_any_mouse_down(cx.listener(
            |view, _event: &MouseDownEvent, _window, _cx| {
                view.press_keeps_focus = true;
            },
        ));
    }
    if props.drag_files.is_some() {
        let drag_id = id.to_string();
        element = element.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _window, _cx| {
                view.press_draggable(&drag_id, event.position);
            }),
        );
    }
    if props.on_pointer {
        let pointer_id = id.to_string();
        element = element.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _window, _cx| {
                // A nested `onPointer` view already has it (press.rs).
                if !view.claims.claim_pointer(&pointer_id) {
                    return;
                }
                view.dragging = Some(pointer_id.clone());
                view.emit_pointer(
                    &pointer_id,
                    crate::events::PointerPhase::Down,
                    event.position,
                    event.modifiers,
                );
            }),
        );
    }
    if props.on_key_down {
        if let Some(focus) = view.key_targets.get(id).map(|target| target.focus.clone()) {
            let key_id = id.to_string();
            let events = view.events.clone();
            let press_focus = focus.clone();
            element = element
                .track_focus(&focus)
                .on_mouse_down(
                    MouseButton::Left,
                    move |_event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                        window.focus(&press_focus, cx);
                    },
                )
                .on_key_down(
                    move |event: &KeyDownEvent, _window: &mut Window, cx: &mut App| {
                        let keystroke = &event.keystroke;
                        events.key_down(
                            &key_id,
                            crate::events::KeyDown {
                                key: keystroke.key.clone(),
                                text: keystroke.key_char.clone(),
                                ctrl: keystroke.modifiers.control,
                                alt: keystroke.modifiers.alt,
                                shift: keystroke.modifiers.shift,
                                platform: keystroke.modifiers.platform,
                                repeat: event.is_held,
                            },
                        );
                        cx.stop_propagation();
                    },
                );
        }
    }
    if props.on_wheel {
        let wheel_id = id.to_string();
        let events = view.events.clone();
        element = element.on_scroll(
            move |event: &sumi::ScrollEvent, window: &mut Window, _cx: &mut App| {
                let (dx, dy) = match event.delta {
                    ScrollDelta::Lines(lines) => (lines.x, lines.y),
                    ScrollDelta::Pixels(pixels) => {
                        let line = f32::from(window.line_height()).max(1.0);
                        (f32::from(pixels.x) / line, f32::from(pixels.y) / line)
                    }
                };
                events.wheel(&wheel_id, dx, dy);
            },
        );
    }
    if props.on_context_menu {
        let menu_id = id.to_string();
        let passes = props.pass_right_press;
        // The innermost `onContextMenu` view under the pointer opens its
        // menu; the ones around it don't (press.rs).
        element = element.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |view, event: &MouseDownEvent, _window, _cx| {
                if view.claims.claim_menu(&menu_id) {
                    view.events.context_menu(
                        &menu_id,
                        f32::from(event.position.x),
                        f32::from(event.position.y),
                        event.modifiers.into(),
                    );
                    if passes {
                        // Sent on to what is under it once it has gone.
                        view.passing = Some(crate::press::PassedPress {
                            node: menu_id.clone(),
                            position: event.position,
                            modifiers: event.modifiers,
                            click_count: event.click_count,
                            released: None,
                            at: std::time::Instant::now(),
                        });
                    }
                }
            }),
        );
    }
    if props.on_press {
        let press_id = id.to_string();
        // Pressing a button inside a drag region is a click, not a move; the
        // innermost pressable under the pointer takes the press (press.rs).
        element = element.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _event: &MouseDownEvent, _window, _cx| {
                view.claims.claim_press(&press_id);
            }),
        );
        if props.press_on_release {
            // A button let go over it presses it though the press began
            // elsewhere (a menu's row reached with the button held, press.rs).
            for button in [MouseButton::Left, MouseButton::Right] {
                let release_id = id.to_string();
                element = element.on_mouse_up(
                    button,
                    cx.listener(move |view, event: &MouseUpEvent, _window, _cx| {
                        if view
                            .claims
                            .release_presses(&release_id, event.button, event.position)
                        {
                            view.events.press(&release_id, event.modifiers.into());
                        }
                    }),
                );
            }
        }
        // Only the view that took the press fires, with the modifiers held
        // (⇧-click, ❖-click). GPUI's own keyboard click (on key up) is
        // ignored: Space and Enter on a focused view press it on key down
        // (focus/).
        element = element.cursor_pointer().on_click(cx.listener(
            move |view, event: &ClickEvent, _window, _cx| {
                if !event.is_keyboard() && view.claims.owns_press(node_id.as_ref()) {
                    view.events
                        .press(node_id.as_ref(), event.modifiers().into());
                }
            },
        ));
    }
    if props.drag_region {
        element = element.on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, window, _cx| {
                match view.claims.claim_drag_region(event.click_count) {
                    #[cfg(target_os = "windows")]
                    Some(DragAction::Move) => crate::titlebar::windows::start_move(window),
                    #[cfg(not(target_os = "windows"))]
                    Some(DragAction::Move) => window.start_window_move(),
                    #[cfg(target_os = "macos")]
                    Some(DragAction::DoubleClick) => window.titlebar_double_click(),
                    #[cfg(not(target_os = "macos"))]
                    Some(DragAction::DoubleClick) => crate::titlebar::zoom(window),
                    None => {}
                }
            }),
        );
    }
    // Last: `onPress` asks for the pointing hand.
    element = match props.cursor {
        Some(Cursor::ColResize) => element.cursor_col_resize(),
        Some(Cursor::RowResize) => element.cursor_row_resize(),
        None => element,
    };
    element.into_any_element()
}

/// Whether a view interacts or scrolls (it then needs an id, and has a hitbox).
fn interactive(props: &ViewProps) -> bool {
    props.on_press
        || props.on_hover
        || props.on_pointer
        || props.on_context_menu
        || props.on_key_down
        || props.on_wheel
        || props.on_drop
        || props.drag_files.is_some()
        || props.drag_region
        || props.focusable
        || props.keeps_focus
        || props.on_window_key
        || props.scroll
        || props.scroll_x
        || props.cursor.is_some()
        || looks::has_looks(props)
}

/// Whether a view draws nothing from its own size: no fill, border, shadow
/// or clip of its bounds, and no hitbox (it neither interacts, scrolls nor
/// occludes). Resized with its children where they were (a row stretched to
/// a window's new width), it draws what it drew (`sumi::Retained::stretchable`).
/// Its children's bounds, and its own (which its parent records), are what
/// the layout says either way.
pub(crate) fn draws_nothing_of_its_size(props: &ViewProps) -> bool {
    let bordered = props.border_width > 0.0
        || [
            props.border_top,
            props.border_bottom,
            props.border_left,
            props.border_right,
        ]
        .iter()
        .any(|width| width.is_some_and(|width| width > 0.0));
    props.background.is_none()
        && !bordered
        && props.shadow.is_none()
        && !props.clip
        && !props.occlude
        && !interactive(props)
}

/// Whether a view scrolls along the way it lays its children out (a column
/// that scrolls down, a row that scrolls across).
fn scrolls_along_its_direction(props: &ViewProps) -> bool {
    match props.direction {
        Direction::Column => props.scroll,
        Direction::Row => props.scroll_x,
    }
}

/// Whether a view laid out along the way its parent scrolls keeps its
/// length there. A scroll view's content scrolls instead of squeezing to fit
/// it, as React Native lays a ScrollView's content out: with CSS's default
/// `flex-shrink: 1`, a child whose least length taffy underestimated (a row
/// of wrapping pills in a narrow window) was squeezed, its last lines out of
/// reach and the next child drawn over them. A view that asks to (`flex`,
/// `flexGrow`, `flexShrink`) still does as it says.
fn keeps_length_in_scroll(props: &ViewProps) -> bool {
    props.shrink.is_none() && props.flex <= 0.0 && props.grow <= 0.0
}

/// CSS `flex: N 1 0%` / React Native `flex: N`: grow from a zero basis. The 0%
/// basis lets taffy skip measuring the subtree for its base size (each nested
/// content-based grow costs another full layout of the subtree); against an
/// indefinite container a percentage basis falls back to content, as in CSS.
pub(crate) fn flex_from_zero<E: Styled>(mut element: E, flex: f32) -> E {
    let style = element.style();
    style.flex_grow = Some(flex);
    style.flex_shrink = Some(1.0);
    style.flex_basis = Some(relative(0.0).into());
    element.min_w(px(0.0)).min_h(px(0.0))
}

/// Record a painted child's bounds (`group`: the retained subtree it is
/// drawn in, `retain.rs`); report a `layout` event when a watched node's
/// bounds changed.
pub(crate) fn record_child_bounds(
    layout: &crate::sim::LayoutMap,
    events: &crate::events::EventSender,
    id: &str,
    watch: bool,
    bounds: sumi::Bounds<sumi::Pixels>,
    group: Option<u64>,
) {
    if layout.record(id, bounds, group) && watch {
        events.resize(id);
    }
}

/// Record the tree's root, which no parent lays out: it fills the window, so
/// its bounds are the window's `size`. Without it a root `onLayout` never
/// heard the window resized (a tile, an edge dragged, a zoom).
pub(crate) fn record_root_bounds(
    layout: &crate::sim::LayoutMap,
    events: &crate::events::EventSender,
    root: &NodeSpec,
    size: sumi::Size<sumi::Pixels>,
) {
    if let Some(id) = node_id(root) {
        let bounds = sumi::Bounds::new(sumi::Point::default(), size);
        record_child_bounds(layout, events, &id, watches_layout(root), bounds, None);
    }
}

/// Whether a node asked for `layout` events when its bounds change.
pub(crate) fn watches_layout(node: &NodeSpec) -> bool {
    matches!(node, NodeSpec::View { props, .. } if props.on_layout && props.id.is_some())
}

/// The id a node carries, if any (views may omit one; inputs always have one).
pub(crate) fn node_id(node: &NodeSpec) -> Option<String> {
    match node {
        NodeSpec::View { props, .. } => props.id.as_deref().map(str::to_owned),
        NodeSpec::Text { .. }
        | NodeSpec::Svg { .. }
        | NodeSpec::Image { .. }
        | NodeSpec::Dots { .. }
        | NodeSpec::TextGrid { .. } => None,
        NodeSpec::Embed { props } => Some(props.id.clone()),
        NodeSpec::Input { props } => Some(props.id.clone()),
    }
}

fn render_text(props: &TextProps, words: &str) -> Div {
    let text = SharedString::from(words.to_owned());
    let element = match props.tab_size {
        // Its own tab stops (a text that mirrors a field's: docs/metal.md, "Tab stops").
        Some(tab_size) => div().child(StyledText::new(text).with_tab_size(tab_size)),
        None => div().child(text),
    };
    styled_text(element, props)
}

/// The look of a text, on the box that holds its words.
fn styled_text(mut element: Div, props: &TextProps) -> Div {
    if let Some(color) = props.color.as_deref().and_then(parse_color) {
        element = element.text_color(rgba(color));
    }
    if let Some(size) = props.size {
        element = element.text_size(px(size));
    }
    if props.weight != Weight::Normal {
        element = element.font_weight(crate::fonts::font_weight(props.weight));
    }
    if props.mono {
        element = element.font_family(mono_family());
    } else if props.display {
        element = element.font_family(crate::fonts::display_family());
    }
    if props.tabular {
        element = element.font_features(crate::fonts::tabular_figures());
    }
    if props.truncate {
        element = one_line(element);
    }
    if let Some(opacity) = props.opacity {
        element = element.opacity(opacity);
    }
    element = match props.align {
        Some(TextAlign::Center) => element.text_center(),
        Some(TextAlign::Right) => element.text_right(),
        Some(TextAlign::Left) | None => element,
    };
    if props.italic {
        element = element.italic();
    }
    if props.underline {
        element = element.underline();
    }
    if props.line_through {
        element = element.line_through();
    }
    if let Some(height) = props.line_height {
        element = element.line_height(px(height));
    }
    element
}

// A one-line text (and a centered box) laid out by GPUI itself, on its test platform.
#[cfg(test)]
mod one_line_tests;

// Texts of two sizes on one baseline, laid out by GPUI on its test platform.
#[cfg(test)]
mod baseline_tests;

// A Settings card and its rows, laid out by GPUI on its test platform.
#[cfg(test)]
mod card_tests;

// Where a wrapped text breaks, laid out by GPUI on its test platform.
#[cfg(test)]
mod wrap_tests;

// Tab stops, laid out by GPUI on its test platform.
#[cfg(test)]
mod tab_tests;

// Pressed and hovered looks, drawn by GPUI on its test platform.
#[cfg(test)]
mod looks_tests;

// Scroll views laid out and driven by GPUI, on its test platform.
#[cfg(test)]
mod scroll_tests;

// Lengths that are fractions of a device pixel, laid out by GPUI on its test platform.
#[cfg(test)]
mod scale_tests;

/// A text cut to one line (`numberOfLines={1}`): as wide as its box, the
/// rest of the line given to an ellipsis.
pub(crate) fn one_line<E: Styled>(element: E) -> E {
    element
        .w_full()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
}

/// The system UI sans family (Tailwind's `font-sans` is the system stack),
/// resolved once through fontconfig: the family `MIRIN_METAL_FONT` names
/// when fontconfig has it (a desktop names its UI face so: Dashi's session
/// names Inter), else fontconfig's `sans-serif` (`fonts::pick_sans`). GPUI's
/// own default (IBM Plex Sans) is rarely installed, and its fallback face has
/// no weights, so `font-semibold`/`font-bold` would not render.
pub(crate) fn sans_family() -> SharedString {
    static FAMILY: OnceLock<SharedString> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let named = std::env::var("MIRIN_METAL_FONT").ok();
            // A family the app bundles (`app_fonts.rs`, registered before
            // the first frame asks) is found as an installed one is.
            crate::fonts::pick_sans(named.as_deref(), |pattern| {
                crate::app_fonts::with_app_families(
                    pattern,
                    crate::app_fonts::families(),
                    fontconfig_families,
                )
            })
            .map(SharedString::from)
            .unwrap_or_else(|| ".SystemUIFont".into())
        })
        .clone()
}

/// Find the UI fonts and warm the text system for them on a thread, as the
/// host starts. `sans_family` asks fontconfig by running `fc-match` (7–8 ms),
/// and the first text shaped in a weight has the text system look at every
/// installed face (2 ms and more): both ran inside the first frame, on the
/// main thread, which until then waits for the GPU. Asked for here, they are
/// there when the first frame wants them: the family at once, then the
/// weights of the first window's tree (`warm_weights`), then `mono_family`,
/// which the first monospace text otherwise waits for mid-frame.
pub(crate) fn warm_fonts(cx: &sumi::App) {
    let text_system = cx.text_system().clone();
    let (weights, first_tree) = mpsc::channel::<Vec<FontWeight>>();
    let warm = move || {
        let family = sans_family();
        // The first window's weights; none when the host ends without one.
        for weight in first_tree.recv().unwrap_or_default() {
            let mut font = sumi::font(family.clone());
            font.weight = weight;
            // One at a time: the first frame waits for at most one of them.
            text_system.prewarm_fonts(&[font]);
        }
        mono_family();
    };
    // Without the thread the first frame finds them itself, as before.
    let started = std::thread::Builder::new()
        .name("FontWarm".to_owned())
        .spawn(warm);
    if started.is_ok() {
        *WARMING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(weights);
    }
}

/// Where the first window says which weights its tree draws text in.
static WARMING: Mutex<Option<mpsc::Sender<Vec<FontWeight>>>> = Mutex::new(None);

/// Tell the warming thread the weights `tree` draws its texts in (the first
/// window's tree; later calls do nothing).
pub(crate) fn warm_weights(tree: &NodeSpec) {
    let waiting = WARMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    if let Some(waiting) = waiting {
        let mut weights = Vec::new();
        text_weights(tree, &mut weights);
        // The thread is gone only if it panicked: nothing to warm then.
        let _ = waiting.send(weights);
    }
}

/// The weights the texts and fields of `node` are drawn in, each once.
fn text_weights(node: &NodeSpec, found: &mut Vec<FontWeight>) {
    let mut note = |weight: Weight| {
        let weight = crate::fonts::font_weight(weight);
        if !found.contains(&weight) {
            found.push(weight);
        }
    };
    match node {
        NodeSpec::View { children, .. } => {
            for child in children {
                text_weights(child, found);
            }
        }
        NodeSpec::Text { props, .. } => note(props.weight),
        NodeSpec::Input { props } => {
            note(Weight::Normal);
            props
                .runs
                .iter()
                .filter_map(|run| run.weight)
                .for_each(note);
        }
        NodeSpec::Svg { .. }
        | NodeSpec::Image { .. }
        | NodeSpec::Dots { .. }
        | NodeSpec::TextGrid { .. }
        | NodeSpec::Embed { .. } => {}
    }
}

/// Every family name of fontconfig's best match for `pattern` (a face is
/// often listed under two: "Inter,Inter Light"), its main name first; none
/// when `fc-match` is missing or fails. fontconfig always matches something,
/// so a name is installed only when it is among these.
pub(crate) fn fontconfig_families(pattern: &str) -> Vec<String> {
    std::process::Command::new("fc-match")
        .args(["-f", "%{family}", pattern])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|families| {
            families
                .split(',')
                .map(str::trim)
                .filter(|family| !family.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The family `mono` text and text grids are set in, resolved once
/// (`fonts::pick_mono`).
pub(crate) fn mono_family() -> SharedString {
    static FAMILY: OnceLock<SharedString> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let named = std::env::var("MIRIN_METAL_MONO_FONT").ok();
            crate::fonts::pick_mono(named.as_deref(), crate::fonts::PLATFORM_MONO, |pattern| {
                crate::app_fonts::with_app_families(
                    pattern,
                    crate::app_fonts::families(),
                    fontconfig_families,
                )
            })
            .into()
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use sumi::HitboxBehavior;

    use super::hitbox_behavior;
    use crate::tree::ViewProps;

    #[test]
    fn an_occluding_view_takes_the_wheel_too() {
        let ground = ViewProps {
            occlude: true,
            ..ViewProps::default()
        };
        // Not `BlockMouseExceptScroll`: the wheel over a menu's ground must not reach the page.
        assert_eq!(hitbox_behavior(&ground), HitboxBehavior::BlockMouse);
        assert_eq!(
            hitbox_behavior(&ViewProps::default()),
            HitboxBehavior::Normal
        );
    }

    use super::record_root_bounds;
    use crate::events::{EventKind, EventSender};
    use crate::sim::LayoutMap;
    use crate::tree::parse_tree;
    use sumi::{px, size};

    #[test]
    fn a_root_that_watches_its_layout_hears_the_window_resized() {
        let (tx, rx) = std::sync::mpsc::channel();
        let layout = LayoutMap::default();
        let events = EventSender::new(tx, layout.clone());
        let root =
            parse_tree(r#"{"type":"view","props":{"id":"1","onLayout":true},"children":[]}"#)
                .expect("test tree must parse");
        let frame = |width: f32, height: f32| {
            layout.begin_frame();
            record_root_bounds(&layout, &events, &root, size(px(width), px(height)));
        };
        frame(274.0, 440.0);
        let opened = rx.try_recv().expect("the first frame reports the root");
        assert_eq!(opened.node_id, "1");
        assert_eq!(opened.kind, EventKind::Resize);
        let bounds = opened.bounds.expect("a resize carries the bounds");
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (0.0, 0.0, 274.0, 440.0)
        );
        // The same size again says nothing.
        frame(274.0, 440.0);
        assert!(rx.try_recv().is_err());
        // Tiled: the window grew, and the root hears it.
        frame(1097.0, 658.0);
        let tiled = rx.try_recv().expect("a new size reports the root");
        let bounds = tiled.bounds.expect("a resize carries the bounds");
        assert_eq!((bounds.width, bounds.height), (1097.0, 658.0));
    }

    #[test]
    fn a_root_that_does_not_watch_its_layout_stays_quiet() {
        let (tx, rx) = std::sync::mpsc::channel();
        let layout = LayoutMap::default();
        let events = EventSender::new(tx, layout.clone());
        let root = parse_tree(r#"{"type":"view","props":{"id":"1"},"children":[]}"#)
            .expect("test tree must parse");
        layout.begin_frame();
        record_root_bounds(&layout, &events, &root, size(px(274.0), px(440.0)));
        assert!(rx.try_recv().is_err());
        // Still recorded, for a driver's layout query.
        assert_eq!(layout.node("1").map(|node| node.width), Some(274.0));
    }

    /// GPUI paints a wrapped right-aligned line from where its ink ends,
    /// not after the space it broke at (forks/gpui `ink_end_x`).
    #[test]
    fn a_wrapped_line_ends_before_the_space_it_broke_at() {
        // "4,420 + 316" 10 px a glyph, wrapped before "+": the line ends after "0".
        let text = "4,420 + 316";
        let before = (0..6).rev().map(|index| (px(index as f32 * 10.0), index));
        assert_eq!(sumi::ink_end_x(px(60.0), before, text), px(50.0));
        // Two spaces, both dropped.
        let text = "ab  cd";
        let before = (0..4).rev().map(|index| (px(index as f32 * 10.0), index));
        assert_eq!(sumi::ink_end_x(px(40.0), before, text), px(20.0));
        // No space at the break: the line ends where the next starts.
        let text = "abcd";
        let before = (0..2).rev().map(|index| (px(index as f32 * 10.0), index));
        assert_eq!(sumi::ink_end_x(px(20.0), before, text), px(20.0));
    }
}
