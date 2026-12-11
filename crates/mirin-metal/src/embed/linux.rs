//! The embed on Linux: its connection, its paint, and the input it sends.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use futures::StreamExt as _;
use sumi::{
    canvas, prelude::*, px, AnyElement, App, Bounds, Context, Corners, CursorStyle, Div,
    DmaBufImage, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    ModifiersChangedEvent, MouseButton, Pixels, Point, Stateful, Window,
};

use super::keys::{key_value, modifier_keys, passes, typed_characters};
use super::link::Link;
use super::protocol::{
    modifiers, KeyAction, KeyValue, ModifierList, Pointer, PointerAction, ToProducer,
    MODIFIERS_PER_MESSAGE,
};
use super::EmbedProps;
use crate::tree::NodeSpec;
use crate::window::RootView;

/// The embeds of a window, by id.
#[derive(Default)]
pub(crate) struct Embeds {
    embeds: HashMap<String, Rc<Embed>>,
    next_serial: u32,
}

struct Embed {
    link: Link,
    /// The keyboard: a press on the embed takes it, and keys go to the
    /// producer while it has it.
    focus: FocusHandle,
    /// The size and scale last told to the producer.
    told: Cell<Option<(u32, u32, u32)>>,
    /// Where the embed was painted, for the pointer's position in it.
    bounds: Cell<Bounds<Pixels>>,
    /// The buffer painted last, and one to release on the next paint.
    painted: Cell<Option<u64>>,
    releasing: Cell<Option<u64>>,
    /// The renderer couldn't import a buffer (said once).
    refused: Cell<bool>,
    /// Errors said once each.
    said: RefCell<Option<String>>,
    /// The modifier keys the producer was told are down.
    held: Cell<u32>,
}

impl Embeds {
    fn get_or_open(&mut self, props: &EmbedProps, cx: &mut Context<RootView>) -> Rc<Embed> {
        if let Some(embed) = self.embeds.get(&props.id) {
            if embed.link.path == props.socket {
                return Rc::clone(embed);
            }
        }
        let (wake_tx, mut wake_rx) = futures::channel::mpsc::unbounded::<()>();
        cx.spawn(async move |this, cx| {
            while wake_rx.next().await.is_some() {
                // The window may be gone: nothing left to paint.
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        self.next_serial = self.next_serial.wrapping_add(1);
        let link = Link::open(
            props.socket.clone(),
            self.next_serial,
            Box::new(move || {
                let _ = wake_tx.unbounded_send(());
            }),
        );
        let embed = Rc::new(Embed {
            link,
            focus: cx.focus_handle(),
            told: Cell::new(None),
            bounds: Cell::new(Bounds::default()),
            painted: Cell::new(None),
            releasing: Cell::new(None),
            refused: Cell::new(false),
            said: RefCell::new(None),
            held: Cell::new(0),
        });
        self.embeds.insert(props.id.clone(), Rc::clone(&embed));
        embed
    }

    /// Closes the connections of embeds no longer in `tree`. By the tree,
    /// not by what a frame rendered: a retained subtree (`retain.rs`) isn't
    /// rendered again, and its embeds are still there.
    pub(crate) fn keep(&mut self, tree: &NodeSpec) {
        if self.embeds.is_empty() {
            return;
        }
        let mut ids = Vec::new();
        collect_ids(tree, &mut ids);
        self.embeds.retain(|id, _| ids.contains(&id.as_str()));
    }
}

fn collect_ids<'a>(node: &'a NodeSpec, out: &mut Vec<&'a str>) {
    match node {
        NodeSpec::Embed { props } => out.push(&props.id),
        NodeSpec::View { children, .. } => {
            for child in children {
                collect_ids(child, out);
            }
        }
        _ => {}
    }
}

fn modifier_bits(modifiers: &Modifiers) -> u32 {
    let mut bits = 0;
    for (on, bit) in [
        (modifiers.shift, modifiers::SHIFT),
        (modifiers.control, modifiers::CONTROL),
        (modifiers.alt, modifiers::ALT),
        (modifiers.platform, modifiers::SUPER),
    ] {
        if on {
            bits |= bit;
        }
    }
    bits
}

fn button_number(button: MouseButton) -> Option<u32> {
    match button {
        MouseButton::Left => Some(1),
        MouseButton::Middle => Some(2),
        MouseButton::Right => Some(3),
        MouseButton::Navigate(_) => None,
    }
}

impl Embed {
    fn local(&self, position: Point<Pixels>) -> (f32, f32) {
        let origin = self.bounds.get().origin;
        (
            f32::from(position.x - origin.x),
            f32::from(position.y - origin.y),
        )
    }

    fn pointer(
        &self,
        action: PointerAction,
        button: u32,
        position: Point<Pixels>,
        mods: u32,
        clicks: u32,
    ) {
        let (x, y) = self.local(position);
        self.link.send(&ToProducer::Pointer(Pointer {
            action,
            button,
            x,
            y,
            modifiers: mods,
            clicks,
        }));
    }

    fn say_once(&self, message: String) {
        let mut said = self.said.borrow_mut();
        if said.as_deref() != Some(message.as_str()) {
            eprintln!("[mirin-metal] embed {}: {message}", self.link.path);
            *said = Some(message);
        }
    }

    /// Sends a key the embed got while it has the keyboard.
    fn key(&self, action: KeyAction, keystroke: &Keystroke, code: Option<u32>) {
        // A modifier held before the embed had the keyboard goes down first.
        self.modifiers(modifier_bits(&keystroke.modifiers));
        // Text an input method commits types each of its characters.
        if let Some(characters) = typed_characters(keystroke.key_char.as_deref()) {
            if action != KeyAction::Up {
                for character in characters {
                    for action in [KeyAction::Down, KeyAction::Up] {
                        self.link.send(&ToProducer::Key {
                            action,
                            code: 0,
                            modifiers: modifier_bits(&keystroke.modifiers),
                            key: KeyValue::new(&character),
                        });
                    }
                }
            }
            return;
        }
        let value = key_value(
            &keystroke.key,
            keystroke.key_char.as_deref(),
            keystroke.modifiers.shift,
        );
        self.link.send(&ToProducer::Key {
            action,
            code: code.unwrap_or(0),
            modifiers: modifier_bits(&keystroke.modifiers),
            key: KeyValue::new(&value),
        });
    }

    /// Sends the modifier keys that went down or came up since the last
    /// state the producer was told (`0` lets go of them all).
    fn modifiers(&self, now: u32) {
        for (action, name) in modifier_keys(self.held.replace(now), now) {
            self.link.send(&ToProducer::Key {
                action,
                code: 0,
                modifiers: now,
                key: KeyValue::new(name),
            });
        }
    }

    /// Tells the producer the buffer layouts (DRM format modifiers) the
    /// renderer imports, for each format it draws.
    fn announce_modifiers(&self, window: &Window) {
        for fourcc in [DmaBufImage::ARGB8888, DmaBufImage::ABGR8888] {
            let modifiers = window.dmabuf_modifiers(fourcc);
            crate::trace::log(format_args!(
                "embed: {} modifiers for {fourcc:#010x}",
                modifiers.len()
            ));
            for chunk in modifiers.chunks(MODIFIERS_PER_MESSAGE) {
                self.link.send(&ToProducer::Modifiers {
                    fourcc,
                    modifiers: ModifierList::new(chunk),
                });
            }
        }
    }

    /// Paints the newest frame over `bounds` and tells the producer what
    /// changed: its size, and buffers it may draw into again.
    fn paint(&self, bounds: Bounds<Pixels>, radius: f32, window: &mut Window, cx: &App) {
        self.bounds.set(bounds);
        let scale = window.scale_factor();
        let size = (
            (f32::from(bounds.size.width) * scale).round() as u32,
            (f32::from(bounds.size.height) * scale).round() as u32,
            scale.to_bits(),
        );
        if self.link.is_connected() && self.told.get() != Some(size) {
            if self.told.get().is_none() {
                // A new connection: the layouts first, so the producer's
                // first buffers can use them.
                self.announce_modifiers(window);
            }
            self.link.send(&ToProducer::Configure {
                width: size.0,
                height: size.1,
                scale,
            });
            self.told.set(Some(size));
        } else if !self.link.is_connected() {
            self.told.set(None);
        }
        if let Some(buffer) = self.releasing.take() {
            crate::trace::log(format_args!("embed: buffer {buffer} released"));
            self.link.send(&ToProducer::Release { buffer });
        }
        let (frame, gone) = self.link.take();
        for id in gone {
            window.release_dmabuf(id);
        }
        let Some(frame) = frame else {
            return;
        };
        match window.paint_dmabuf(bounds, Corners::all(px(radius)), &frame.image) {
            Ok(true) => {}
            Ok(false) => {
                if !self.refused.replace(true) {
                    self.say_once("this renderer can't show other processes' buffers".into());
                }
                return;
            }
            Err(error) => {
                self.say_once(format!("{error:#}"));
                return;
            }
        }
        let buffer = frame.info.buffer;
        if self.painted.get() != Some(buffer) {
            crate::trace::log(format_args!(
                "embed: frame {} (buffer {buffer}) painted",
                frame.info.sequence
            ));
            // When, and at what rate, so the producer paces to the display
            // (Chromium's BeginFrames follow it) instead of guessing 60 Hz.
            let interval_ns = window
                .refresh_interval(cx)
                .and_then(|interval| u32::try_from(interval.as_nanos()).ok())
                .unwrap_or(0);
            self.link.send(&ToProducer::Presented {
                sequence: frame.info.sequence,
                time_ns: monotonic_ns(),
                interval_ns,
            });
        }
        match self.painted.replace(Some(buffer)) {
            Some(previous) if previous != buffer => {
                // Released on the next paint, once this frame has gone to
                // the GPU; asked for now, so an idle window still sends it.
                self.releasing.set(Some(previous));
                window.request_animation_frame();
            }
            _ => {}
        }
    }
}

pub(super) fn render(
    props: &EmbedProps,
    sized: Stateful<Div>,
    view: &mut RootView,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let embed = view.embeds.get_or_open(props, cx);
    let radius = props.corner_radius;
    let painter = Rc::clone(&embed);
    let element = sized.child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| painter.paint(bounds, radius, window, cx),
        )
        .size_full(),
    );
    let (down, up, moving, wheel, hover) = (
        Rc::clone(&embed),
        Rc::clone(&embed),
        Rc::clone(&embed),
        Rc::clone(&embed),
        Rc::clone(&embed),
    );
    let (focus, blur) = (Rc::clone(&embed), Rc::clone(&embed));
    let (pressed, released) = (Rc::clone(&embed), Rc::clone(&embed));
    let changed = Rc::clone(&embed);
    // The window's shortcuts skip the producer and reach the window's keys.
    let (pass_down, pass_up) = (
        Rc::new(props.pass_keys.clone()),
        Rc::new(props.pass_keys.clone()),
    );
    element
        .cursor(cursor_style(embed.link.cursor()))
        .track_focus(&embed.focus)
        .on_mouse_down_out(move |_, _, _| {
            // The page would otherwise think a key it no longer hears is held.
            blur.modifiers(0);
            blur.link.send(&ToProducer::Focus { focused: false });
        })
        .on_any_mouse_down(move |event, window, cx| {
            window.focus(&focus.focus, cx);
            focus.link.send(&ToProducer::Focus { focused: true });
            if let Some(button) = button_number(event.button) {
                down.pointer(
                    PointerAction::Down,
                    button,
                    event.position,
                    modifier_bits(&event.modifiers),
                    event.click_count as u32,
                );
            }
        })
        .capture_any_mouse_up(move |event, _, _| {
            if let Some(button) = button_number(event.button) {
                up.pointer(
                    PointerAction::Up,
                    button,
                    event.position,
                    modifier_bits(&event.modifiers),
                    event.click_count as u32,
                );
            }
        })
        .on_mouse_move(move |event, _, _| {
            moving.pointer(
                PointerAction::Move,
                0,
                event.position,
                modifier_bits(&event.modifiers),
                0,
            );
        })
        .on_scroll(move |event, _, _| {
            let delta = event.delta.pixel_delta(px(40.0));
            let (x, y) = wheel.local(event.position);
            wheel.link.send(&ToProducer::Scroll {
                x,
                y,
                dx: -f32::from(delta.x),
                dy: -f32::from(delta.y),
                modifiers: modifier_bits(&event.modifiers),
            });
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let keystroke = &event.keystroke;
            if passes(
                &pass_down,
                modifier_bits(&keystroke.modifiers),
                &keystroke.key,
            ) {
                return;
            }
            let action = if event.is_held {
                KeyAction::Repeat
            } else {
                KeyAction::Down
            };
            pressed.key(action, &event.keystroke, event.key_code);
            cx.stop_propagation();
        })
        .on_modifiers_changed(move |event: &ModifiersChangedEvent, _, _| {
            changed.modifiers(modifier_bits(&event.modifiers));
        })
        .on_key_up(move |event: &KeyUpEvent, _, cx| {
            let keystroke = &event.keystroke;
            if passes(
                &pass_up,
                modifier_bits(&keystroke.modifiers),
                &keystroke.key,
            ) {
                return;
            }
            released.key(KeyAction::Up, &event.keystroke, event.key_code);
            cx.stop_propagation();
        })
        .on_hover(move |hovered, _, _| {
            if !hovered {
                hover.pointer(PointerAction::Leave, 0, Point::default(), 0, 0);
            }
        })
        .into_any_element()
}

/// The pointer's shape for a `cursor` message's value (`protocol::cursors`).
fn cursor_style(cursor: u32) -> CursorStyle {
    use super::protocol::cursors;
    match cursor {
        cursors::POINTER => CursorStyle::PointingHand,
        cursors::TEXT => CursorStyle::IBeam,
        cursors::CROSSHAIR => CursorStyle::Crosshair,
        cursors::GRAB => CursorStyle::OpenHand,
        cursors::GRABBING => CursorStyle::ClosedHand,
        cursors::NOT_ALLOWED => CursorStyle::OperationNotAllowed,
        cursors::EW_RESIZE => CursorStyle::ResizeLeftRight,
        cursors::NS_RESIZE => CursorStyle::ResizeUpDown,
        cursors::NESW_RESIZE => CursorStyle::ResizeUpRightDownLeft,
        cursors::NWSE_RESIZE => CursorStyle::ResizeUpLeftDownRight,
        cursors::COL_RESIZE => CursorStyle::ResizeColumn,
        cursors::ROW_RESIZE => CursorStyle::ResizeRow,
        cursors::VERTICAL_TEXT => CursorStyle::IBeamCursorForVerticalLayout,
        cursors::CONTEXT_MENU => CursorStyle::ContextualMenu,
        cursors::COPY => CursorStyle::DragCopy,
        cursors::ALIAS => CursorStyle::DragLink,
        _ => CursorStyle::Arrow,
    }
}

/// Now on `CLOCK_MONOTONIC`, the clock producers time frames on (Chromium's
/// `base::TimeTicks` on Linux).
fn monotonic_ns() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    u64::try_from(now.tv_sec).unwrap_or(0) * 1_000_000_000 + u64::try_from(now.tv_nsec).unwrap_or(0)
}
