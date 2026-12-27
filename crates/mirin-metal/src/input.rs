//! The `input` node: a text field whose editing state (buffer, caret,
//! selection, focus, an input method's composition) lives in the renderer.
//! The driver sees `change`, `submit`, and `selection` events and may reset
//! the contents through `value` and the selection through `selection`. The
//! editing itself is `field.rs`; the pointer and the driver's selection are
//! `selection.rs`; input methods reach the field through `ime.rs`.
// conventions: >300 lines — one field from its props to its listeners; split when next touched

use std::ops::Range;
use std::rc::Rc;

use sumi::{
    div, prelude::*, px, rgba, AnyElement, App, ClipboardItem, Context, ElementId, HighlightStyle,
    Hsla, KeyDownEvent, MouseButton, MouseDownEvent, SharedString, StyledText, UnderlineStyle,
    Window,
};

use crate::caret::blink::{self, Place};
use crate::caret::{paint_caret, paint_selection, placeholder_inset, Drawn};
use crate::field::{Clipboard, Display, Edit, KeyEnv, Lines};
use crate::follow::{Follow, Followed, CARET_ROOM};
use crate::ime::{caret_rect, CaretReported, FieldInput};
use crate::marks::{highlight_ranges, highlight_words, paint_highlights, paint_line_numbers};
use crate::render::mono_family;
use crate::selection::{follow_drag, PressProps};
use crate::tree::{parse_color, InputProps, TextAlign};
use crate::window::RootView;

pub(crate) fn render_input(
    props: &InputProps,
    view: &mut RootView,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let Some(state) = view.inputs.get_mut(&props.id) else {
        // `sync_inputs` always runs before render; reaching here is a bug.
        return div().into_any_element();
    };
    state.drawn_in = view.live;
    let focused = state.focus.is_focused(window);
    if !focused {
        // A composition belongs to the field with the keyboard; the caret
        // is told again when it comes back.
        state.field.preedit = None;
        state.caret_reported.set(None);
    }
    // The caret shows in the active window's field with the keyboard, and
    // not over a selection (its wash says where you are); it blinks (`caret/blink.rs`).
    let caret_opacity = caret_opacity(view, props, focused, window, cx);
    let state = &view.inputs[&props.id];
    let node_id: SharedString = props.id.clone().into();

    let mut element = div()
        .id(ElementId::Name(node_id.clone()))
        .track_focus(&state.focus)
        .cursor_text()
        .flex()
        .flex_col();
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if window.is_a11y_active() {
        element = crate::access::native::input(element, props, &state.field, cx);
    }
    // One line at the right edge sits there by layout; a longer one is
    // shifted to keep its caret in view (`follow.rs`).
    let at_right = !props.multiline && props.align == Some(TextAlign::Right);
    if props.multiline {
        element = element.items_start().justify_start();
    } else {
        element = element
            .justify_center()
            .whitespace_nowrap()
            .overflow_hidden();
    }
    if props.padding > 0.0 {
        // One line in a field of a set height is centered in it: padding
        // above and below would only take the line's room (metal-ui's
        // `h-8 px-3` is 12 px of padding in 32: 8 px for a 20 px line, cut).
        element = if !props.multiline && props.height.is_some() {
            element.px(px(props.padding))
        } else {
            element.p(px(props.padding))
        };
    }
    // A side of its own (a glyph drawn over the field's start).
    let (left, right) = sides(props);
    if let Some(left) = props.padding_left {
        element = element.pl(px(left));
    }
    if let Some(right) = props.padding_right {
        element = element.pr(px(right));
    }
    // Line numbers take room at the text's left (`marks.rs`).
    let line_numbers = props
        .line_numbers
        .as_ref()
        .filter(|_| props.multiline && !props.secure)
        .and_then(|numbers| Some((numbers.width.max(0.0), parse_color(&numbers.color)?)));
    if let Some((width, _)) = line_numbers {
        element = element.pl(px(left + width));
    }
    // Flex first so an explicit `minHeight` below wins over its zero minimum.
    if props.flex > 0.0 {
        element = crate::render::flex_from_zero(element, props.flex);
    }
    if let Some(width) = props.width {
        element = element.w(px(width));
    }
    if let Some(fraction) = props.width_percent {
        element = element.w(sumi::relative(fraction));
    }
    if let Some(height) = props.height {
        element = element.h(px(height));
    }
    if let Some(height) = props.min_height {
        element = element.min_h(px(height));
    }
    if props.fill {
        element = element.size_full();
    }
    if let Some(color) = props.background.as_deref().and_then(parse_color) {
        element = element.bg(rgba(color));
    }
    if props.corner_radius > 0.0 {
        element = element.rounded(px(props.corner_radius));
    }
    let border = if focused {
        props
            .focus_border_color
            .as_deref()
            .or(props.border_color.as_deref())
    } else {
        props.border_color.as_deref()
    };
    if let Some(color) = border.and_then(parse_color) {
        element = element.border_1().border_color(rgba(color));
    }
    if let Some(size) = props.size {
        element = element.text_size(px(size));
    }
    if props.mono {
        element = element.font_family(mono_family());
    }

    // Content: the buffer (with an input method's composition at the caret,
    // underlined), or the placeholder. The selection's wash is painted
    // behind it and the caret over it, neither taking room in the text.
    let field = &state.field;
    let showing_placeholder = field.buffer.is_empty() && !focused;
    let display = if showing_placeholder {
        Display::plain(props.placeholder.clone().unwrap_or_default())
    } else {
        field.display_with_selection(
            focused,
            focused || view.focus.covered(&props.id),
            props.secure,
        )
    };
    let caret = display.caret;
    let color = if showing_placeholder {
        props
            .placeholder_color
            .as_deref()
            .or(props.color.as_deref())
    } else {
        props.color.as_deref()
    };
    if let Some(color) = color.and_then(parse_color) {
        element = element.text_color(rgba(color));
    }
    // The driver's runs (`runs.rs`) under the composition's underline; a
    // placeholder or a secure field's bullets are drawn plain.
    let styled = if showing_placeholder || props.secure || props.runs.is_empty() {
        crate::runs::Styled {
            highlights: highlights(&display),
            sizes: Vec::new(),
            families: Vec::new(),
        }
    } else {
        crate::runs::style(
            &props.runs,
            &field.buffer,
            &display.text,
            &display.buffer_bytes(),
            highlights(&display).pop(),
        )
    };
    // The highlights' words in their own colours (`textColor`), then the
    // selected words in theirs (`selectionTextColor`), on top.
    let plain = showing_placeholder || props.secure;
    let marked_words: Vec<(Range<usize>, Hsla)> = if plain {
        Vec::new()
    } else {
        highlight_words(&field.buffer, &display, &props.highlights)
            .into_iter()
            .map(|(range, color)| (range, rgba(color).into()))
            .collect()
    };
    let highlights = crate::runs::with_words(styled.highlights, &marked_words);
    let selected_words = props.selection_text_color.as_deref().and_then(parse_color);
    let highlights = match (selected_words, display.selection.clone()) {
        (Some(color), Some(selected)) if !showing_placeholder => {
            crate::runs::with_selected_words(highlights, selected, rgba(color).into())
        }
        _ => highlights,
    };
    let mut text =
        StyledText::new(SharedString::from(display.text.clone())).with_highlights(highlights);
    if let Some(tab_size) = props.tab_size {
        text = text.with_tab_size(tab_size);
    }
    if props.multiline && !styled.sizes.is_empty() {
        text = text.with_paragraph_sizes(styled.sizes);
    }
    if !styled.families.is_empty() {
        text = text.with_font_family_overrides(crate::runs::families::overrides(&styled.families));
    }
    let layout = text.layout().clone();
    // The driver's highlights, behind the text and under the selection.
    let marked = if showing_placeholder || props.secure {
        Vec::new()
    } else {
        highlight_ranges(&field.buffer, &display, &props.highlights)
    };
    if !marked.is_empty() {
        let (layout, shown) = (layout.clone(), display.text.clone());
        element = element.child(
            sumi::canvas(
                |_, _, _| {},
                move |_, (), window, _| paint_highlights(&layout, &shown, &marked, window),
            )
            .absolute()
            .size_0(),
        );
    }
    if let Some((_, color)) = line_numbers {
        let (layout, shown) = (layout.clone(), display.text.clone());
        element = element.child(
            sumi::canvas(
                |_, _, _| {},
                move |_, (), window, cx| {
                    let inset = if showing_placeholder {
                        placeholder_inset(window.scale_factor())
                    } else {
                        px(0.0)
                    };
                    paint_line_numbers(
                        &layout,
                        &shown,
                        showing_placeholder,
                        inset,
                        color,
                        window,
                        cx,
                    );
                },
            )
            .absolute()
            .size_0(),
        );
    }
    if let Some(range) = display.selection.clone() {
        let color = props
            .selection_color
            .as_deref()
            .and_then(parse_color)
            .unwrap_or(SELECTION_COLOR);
        let (layout, shown) = (layout.clone(), display.text.clone());
        element = element.child(
            sumi::canvas(
                |_, _, _| {},
                move |_, (), window, _| {
                    paint_selection(&layout, &shown, range, rgba(color).into(), window);
                },
            )
            .absolute()
            .size_0(),
        );
    }
    // A placeholder starts past the caret's place, focused or not, so the
    // caret never covers its first letter and focus doesn't move it.
    let inset = placeholder_inset(window.scale_factor());
    let follow = (!props.multiline).then(|| Follow {
        scroll: Rc::clone(&state.scroll),
        layout: layout.clone(),
        text: display.text.as_str().into(),
        caret,
        field: Rc::default(),
        padding: (left, right),
        scale: (!at_right).then(|| window.scale_factor()),
    });
    if let Some(follow) = &follow {
        // Before the text, which is placed by where the field is.
        let field = Rc::clone(&follow.field);
        element = element.child(
            sumi::canvas(
                move |bounds, _, _| field.set(Some(bounds)),
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0(),
        );
    }
    let mut body = match &follow {
        Some(follow) if !at_right => div().child(Followed {
            text,
            follow: follow.clone(),
        }),
        _ => div().child(text),
    };
    if showing_placeholder {
        body = body.pl(inset);
    }
    // Empty and focused: the placeholder stays, muted, right after the caret,
    // until the first character replaces it (as a search field's hint does).
    let hint = props.placeholder.as_deref().filter(|hint| {
        focused && field.buffer.is_empty() && field.preedit.is_none() && !hint.is_empty()
    });
    if let Some(hint) = hint {
        let mut placeholder = div().ml(inset).child(SharedString::from(hint.to_owned()));
        if let Some(color) = props.placeholder_color.as_deref().and_then(parse_color) {
            placeholder = placeholder.text_color(rgba(color));
        }
        body = div().flex().flex_row().child(body).child(placeholder);
    }
    if props.multiline {
        body = body.size_full().whitespace_normal();
    } else {
        body = body.flex_none();
        if at_right {
            let shift = state.scroll.get();
            body = body.relative().left(px(-shift)).mr(px(CARET_ROOM));
        }
    }
    if props.multiline {
        element = element.child(body);
    } else {
        // The line is cut at the content box, not the border: a text longer
        // than its box (scrolled to its caret, or not) keeps the field's
        // padding clear at both ends, as the shown room `follow.rs` uses.
        let mut clip = div()
            .flex()
            .flex_col()
            .justify_center()
            .w_full()
            .overflow_hidden();
        if at_right {
            clip = clip.items_end();
        }
        element = element.child(clip.child(body));
    }
    if let (Some(index), Some(opacity)) = (caret, caret_opacity) {
        let (layout, shown) = (layout.clone(), display.text.clone());
        element = element.child(
            sumi::canvas(
                |_, _, _| {},
                move |_, (), window, _| paint_caret(&layout, &shown, index, opacity, window),
            )
            .absolute()
            .size_0(),
        );
    }

    // What was drawn where, for the pointer and the arrows (`caret.rs`), and
    // the pointer wherever it goes, for a press that selects (`selection.rs`).
    let shown = display.text.clone();
    let drawn = Drawn {
        field: field.clone(),
        display,
        layout: layout.clone(),
        placeholder: showing_placeholder,
    };
    let cell = Rc::clone(&state.selection.drawn);
    let (view, id, multiline) = (cx.weak_entity(), props.id.clone(), props.multiline);
    element = element.child(
        sumi::canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                if let Some(follow) = follow {
                    follow.after_paint(window);
                }
                cell.replace(Some(drawn));
                follow_drag(view, id, multiline, window);
            },
        )
        .absolute()
        .size_0(),
    );

    // Only an editable, non-secure field takes an input method's text.
    if focused && !props.secure && !field.read_only {
        let handler = FieldInput {
            view: cx.entity(),
            id: props.id.clone(),
            multiline: props.multiline,
            on_change: props.on_change,
            drawn: field.clone(),
            text: shown,
            layout,
        };
        let focus = state.focus.clone();
        let reported = Rc::clone(&state.caret_reported);
        element = element.child(
            sumi::canvas(
                |_, _, _| {},
                move |_, (), window, cx| {
                    let at =
                        caret.and_then(|index| caret_rect(&handler.layout, &handler.text, index));
                    window.handle_input(&focus, handler, cx);
                    tell_caret(&reported, at, window);
                },
            )
            .absolute()
            .size_0(),
        );
    }

    // A press focuses and places the caret (or selects); keys edit the buffer.
    let focus_id = props.id.clone();
    let press = PressProps {
        multiline: props.multiline,
        on_change: props.on_change,
        runs: props
            .runs
            .iter()
            .any(|run| run.press)
            .then(|| props.runs.clone()),
    };
    // A press in the field that has the keyboard (its text, its scroll
    // bar) keeps it there; one anywhere else gives it back to the window
    // (`focus/`). Capture runs before the window's own listener reads it.
    let pressed_id = props.id.clone();
    element = element.capture_any_mouse_down(cx.listener(
        move |view, _event: &MouseDownEvent, window, _cx| {
            if view
                .inputs
                .get(&pressed_id)
                .is_some_and(|state| state.focus.is_focused(window))
            {
                view.press_keeps_focus = true;
            }
        },
    ));
    element = element.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
            view.claims.prevent_window_drag();
            if let Some(state) = view.inputs.get(&focus_id) {
                window.focus(&state.focus, cx);
            }
            view.press_field(&focus_id, event, &press);
            cx.notify();
        }),
    );
    if props.on_context_menu {
        let menu_id = props.id.clone();
        // The innermost `onContextMenu` under the pointer opens its menu (press.rs).
        element = element.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |view, event: &MouseDownEvent, _window, _cx| {
                if view.claims.claim_menu(&menu_id) {
                    view.field_menu(&menu_id, event);
                }
            }),
        );
    }
    let key_id = props.id.clone();
    let multiline = props.multiline;
    let submit_on_enter = props.submit_on_enter;
    let insert_tab = props.insert_tab;
    let shift_tab_key = props.shift_tab_key;
    let secure = props.secure;
    let on_change = props.on_change;
    let on_submit = props.on_submit;
    let next_on_submit = props.focus_next_on_submit;
    let on_key = props.on_key;
    element = element.on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
        // A key in the field: its caret is shown, steady, whatever the key does.
        view.caret_blink.poke(cx.background_executor().now());
        view.draw_field(&key_id, cx);
        let outcome = {
            let Some(state) = view.inputs.get_mut(&key_id) else {
                return;
            };
            // The drawn lines, while the field is still the one drawn.
            let drawn = state.selection.drawn.borrow();
            let lines = drawn
                .as_ref()
                .filter(|drawn| drawn.field.lays_out_as(&state.field))
                .map(|drawn| drawn as &dyn Lines);
            let mut clipboard = SystemClipboard(cx);
            let mut env = KeyEnv {
                multiline,
                submit_on_enter,
                insert_tab,
                shift_tab_to_driver: insert_tab && shift_tab_key,
                secure,
                clipboard: &mut clipboard,
                lines,
            };
            state.field.key(&event.keystroke, &mut env)
        };
        // A key the field took stops here: the text it typed must not reach
        // the input handler as well (GPUI hands an unhandled key's text to it).
        // Shift+Tab sent to the driver is taken too: nothing else moves the
        // keyboard or types it.
        if !matches!(outcome, Edit::None | Edit::Key(_)) || outcome == Edit::Key("Shift+Tab") {
            cx.stop_propagation();
        }
        match outcome {
            Edit::None => {}
            Edit::FocusNext => view.focus_neighbor(&key_id, 1, window, cx),
            Edit::FocusPrevious => view.focus_neighbor(&key_id, -1, window, cx),
            Edit::Changed => {
                if on_change {
                    view.report_change(&key_id);
                }
                view.report_selection(&key_id);
            }
            Edit::Moved => {
                view.report_selection(&key_id);
            }
            Edit::Handled => {}
            Edit::Submitted => {
                if on_submit {
                    if let Some(state) = view.inputs.get(&key_id) {
                        view.events.submit(&key_id, &state.field.buffer);
                    }
                }
                // Before the driver hears of it: the next key already goes there.
                if next_on_submit {
                    view.focus_neighbor(&key_id, 1, window, cx);
                }
            }
            Edit::Key(key) => {
                // Shift+Tab reaches a field that asked for it (`shiftTabKey`) alone.
                if on_key || key == "Shift+Tab" {
                    view.events.key(&key_id, key);
                }
            }
        }
    }));

    element.into_any_element()
}

/// The caret's opacity this frame, or `None` when it shows not at all: the
/// window is not the active one, the field has no keyboard, or text is selected.
fn caret_opacity(
    view: &mut RootView,
    props: &InputProps,
    focused: bool,
    window: &Window,
    cx: &Context<RootView>,
) -> Option<blink::Ink> {
    if view.caret_in == view.live {
        view.caret_blink.look();
    }
    let field = &view.inputs.get(&props.id)?.field;
    if !focused || !window.is_window_active() || field.has_selection() {
        return None;
    }
    let mut id = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&props.id, &mut id);
    let composing = field.preedit.as_deref().map(str::len);
    let place = Place {
        field: std::hash::Hasher::finish(&id),
        cursor: field.cursor,
        anchor: field.anchor,
        text: field.buffer.len(),
        composing,
    };
    let mode = blink::mode(composing.is_some());
    view.caret_in = view.live;
    Some(
        view.caret_blink
            .caret(place, cx.background_executor().now(), mode),
    )
}

/// What a selection is drawn on without a `selectionColor`: a translucent blue.
const SELECTION_COLOR: u32 = 0x3584_e44d;

/// The composition, underlined (the selection and the caret are painted
/// beside the text, `caret.rs`).
fn highlights(display: &Display) -> Vec<(Range<usize>, HighlightStyle)> {
    let underline = UnderlineStyle {
        thickness: px(1.0),
        color: None,
        wavy: false,
    };
    let style = HighlightStyle {
        underline: Some(underline),
        ..HighlightStyle::default()
    };
    display
        .composition
        .clone()
        .map(|range| (range, style))
        .into_iter()
        .collect()
}

/// The system clipboard (Cut, Copy, Paste), as a field reads and writes it.
struct SystemClipboard<'a>(&'a App);

impl Clipboard for SystemClipboard<'_> {
    fn read(&mut self) -> Option<String> {
        self.0.read_from_clipboard().and_then(|item| item.text())
    }

    fn write(&mut self, text: &str) {
        self.0
            .write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    }
}

/// Tell the input method where the caret is when it has moved (or the field
/// just took the keyboard), for its candidates to go under it.
fn tell_caret(reported: &CaretReported, at: Option<sumi::Bounds<sumi::Pixels>>, window: &Window) {
    if at.is_some() && reported.replace(at) != at {
        window.invalidate_character_coordinates();
    }
}

/// The room at the text's left and right: `paddingLeft` and `paddingRight`
/// where given, else `padding`.
fn sides(props: &InputProps) -> (f32, f32) {
    (
        props.padding_left.unwrap_or(props.padding),
        props.padding_right.unwrap_or(props.padding),
    )
}

#[cfg(test)]
mod tests {
    use super::sides;
    use crate::tree::InputProps;

    #[test]
    fn a_side_of_its_own_wins_over_padding_and_the_other_keeps_it() {
        let props = InputProps {
            padding: 6.0,
            padding_left: Some(26.0),
            ..InputProps::default()
        };
        assert_eq!(sides(&props), (26.0, 6.0));
        assert_eq!(
            sides(&InputProps {
                padding: 4.0,
                ..InputProps::default()
            }),
            (4.0, 4.0)
        );
    }
}
