//! Pointer capture for draggable nodes (sliders, resize handles). A press on
//! a node with `onPointer` starts a capture; moves and the release are then
//! reported wherever the pointer goes, until the button lifts. That includes
//! outside the window: while a button is held the compositor keeps sending
//! the pointer to the surface it was pressed on, so the listeners are
//! window-wide, not tied to the root's hitbox (which stops at the window's
//! edge, and left a drag that ended outside it stuck).
//!
//! Every phase says the modifiers held, as a press does. A modifier pressed
//! or let go while the button is down and the pointer still sends a move
//! where the pointer is, so a drag's rule (⇧ adds, ❖ toggles) changes at
//! once and not at the next move.

use sumi::{
    canvas, div, prelude::*, AnyElement, Context, DispatchPhase, DragMoveEvent, ExternalPaths,
    Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Window,
};

use crate::events::PointerPhase;
use crate::patch::Touched;
use crate::press::{PassNext, PassedPress};
use crate::tree::NodeSpec;
use crate::window::RootView;

impl RootView {
    /// Report a pointer phase for `node_id` with its last painted bounds and
    /// the modifiers held.
    pub(crate) fn emit_pointer(
        &self,
        node_id: &str,
        phase: PointerPhase,
        position: Point<Pixels>,
        modifiers: Modifiers,
    ) {
        self.events.pointer(
            node_id,
            phase,
            f32::from(position.x),
            f32::from(position.y),
            self.layout.node(node_id),
            modifiers.into(),
        );
    }

    /// A modifier went down or up. During a capture that is a move where the
    /// pointer already is, with the new modifiers.
    pub(crate) fn modifiers_changed(&self, event: &ModifiersChangedEvent, window: &Window) {
        if let Some(id) = self.dragging.as_deref() {
            self.emit_pointer(
                id,
                PointerPhase::Move,
                window.mouse_position(),
                event.modifiers,
            );
        } else if let Some(id) = hover_target(&self.tree) {
            self.emit_pointer(
                id,
                PointerPhase::Hover,
                window.mouse_position(),
                event.modifiers,
            );
        }
    }

    /// A new tree came: the right press a `passRightPress` view took is
    /// to go on when the view has left it (`pass_on`), and is dropped when
    /// it stayed too long (press.rs).
    pub(crate) fn take_passed(&mut self) -> Option<PassedPress> {
        let passing = self.passing.as_ref()?;
        let present = self.tree.find(&passing.node).is_some();
        match passing.next(present, std::time::Instant::now()) {
            PassNext::Wait => None,
            PassNext::Drop => {
                crate::trace::log(format_args!(
                    "press: a right press for {} dropped (its view stayed)",
                    passing.node
                ));
                self.passing = None;
                None
            }
            PassNext::Send => self.passing.take(),
        }
    }

    /// The tree changed: the view found in the one before still stands when
    /// no such view came, went or changed (finding it looks at every node).
    pub(crate) fn keep_hover_target(&mut self, touched: Touched) {
        let generation = self.tree.generation();
        if self.hover_view.0 + 1 == generation && !touched.contains(Touched::HOVERS) {
            self.hover_view.0 = generation;
        }
    }

    /// A move with no button held: the `pointerHover` view hears it.
    fn hovered(&mut self, event: &MouseMoveEvent) {
        if self.dragging.is_some() || event.pressed_button.is_some() {
            return;
        }
        let generation = self.tree.generation();
        if self.hover_view.0 != generation {
            self.hover_view = (generation, hover_target(&self.tree).map(str::to_string));
        }
        if let Some(id) = self.hover_view.1.as_deref() {
            self.emit_pointer(id, PointerPhase::Hover, event.position, event.modifiers);
        }
    }
}

/// The first view in the tree with `onPointer` and `pointerHover` (and an id).
pub(crate) fn hover_target(node: &NodeSpec) -> Option<&str> {
    let NodeSpec::View { props, children } = node else {
        return None;
    };
    if props.on_pointer && props.pointer_hover {
        if let Some(id) = props.id.as_deref() {
            return Some(id);
        }
    }
    children.iter().find_map(hover_target)
}

/// Wrap the rendered tree so moves and the release reach an active capture.
pub(crate) fn capture_root(content: AnyElement, cx: &mut Context<RootView>) -> AnyElement {
    let view = cx.weak_entity();
    // Window-wide listeners have to be registered while painting; a canvas
    // with nothing to draw is the place.
    let listeners = canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            // Each press starts unclaimed; the capture phase runs before any
            // node's listener (a drag region asks whether a descendant took
            // the press, and only the innermost handler takes it: press.rs).
            let presses = view.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                // No automatic focus on mouse down: fields and key-taking
                // views focus themselves, a focusable view doesn't (focus/).
                window.prevent_default();
                let _ = presses.update(cx, |view, cx| {
                    view.pointer_pressed(window, cx);
                    view.claims.pressed_at(event.button, event.position);
                    // A new press: one still waiting to be passed on is
                    // the person's no longer (press.rs).
                    view.passing = None;
                    match event.button {
                        MouseButton::Left => {
                            view.drag_released();
                            view.claims.begin_left();
                        }
                        MouseButton::Right => view.claims.begin_right(),
                        _ => {}
                    }
                });
            });
            let moves = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let _ = moves.update(cx, |view, cx| {
                    if let Some(id) = view.dragging.clone() {
                        view.emit_pointer(&id, PointerPhase::Move, event.position, event.modifiers);
                    }
                    view.hovered(event);
                    view.drag_moved(
                        event.position,
                        event.pressed_button == Some(MouseButton::Left) && !cx.has_active_drag(),
                        window,
                        cx,
                    );
                });
            });
            // Win32 reports the final cursor position on exit, even if the
            // previous move was over an occluding non-client button.
            #[cfg(target_os = "windows")]
            {
                let exits = view.clone();
                window.on_mouse_event(move |event: &sumi::MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = exits.update(cx, |view, _| {
                            view.hovered(&MouseMoveEvent {
                                position: event.position,
                                pressed_button: event.pressed_button,
                                modifiers: event.modifiers,
                            });
                        });
                    }
                });
            }
            let lets_go = view.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let _ = lets_go.update(cx, |view, _| {
                    view.claims.begin_release();
                    if event.button == MouseButton::Right {
                        if let Some(passing) = view.passing.as_mut() {
                            passing.released = Some((event.position, event.modifiers));
                        }
                    }
                });
            });
            let releases = view;
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                let _ = releases.update(cx, |view, _| {
                    view.drag_released();
                    if let Some(id) = view.dragging.take() {
                        view.emit_pointer(&id, PointerPhase::Up, event.position, event.modifiers);
                    }
                });
            });
        },
    )
    .absolute()
    .size_0();
    div()
        .id("mirin-root")
        .size_full()
        .font_family(crate::render::sans_family())
        .on_drag_move::<ExternalPaths>(cx.listener(
            |view, event: &DragMoveEvent<ExternalPaths>, window, cx| {
                let paths = event.drag(cx).clone();
                view.files_over(event.event.position, &paths, window);
            },
        ))
        .on_drop::<ExternalPaths>(cx.listener(|view, paths: &ExternalPaths, window, _cx| {
            view.files_dropped(window.mouse_position(), paths, window);
        }))
        .child(content)
        .child(listeners)
        .into_any_element()
}

/// Send on a right press its view let go of (`RootView::take_passed`): the
/// tree without the view is drawn now, not when the compositor next asks
/// for a frame (which a window out of sight may not do for a while), so the
/// press finds what is under it there, an embed included, at once. The
/// compositor is shown that frame when it next asks.
pub(crate) fn pass_on(passed: PassedPress, window: &mut Window, cx: &mut sumi::App) {
    crate::trace::log(format_args!(
        "press: a right press passed on from {}",
        passed.node
    ));
    if window.is_dirty() {
        window.draw(cx).clear(cx);
    }
    for input in passed.replay(window.mouse_position()) {
        let _ = window.dispatch_event(input, cx);
    }
}
