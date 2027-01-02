//! Connection, painting and input shared by the platform embed transports.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use futures::StreamExt as _;
use sumi::{
    canvas, point, prelude::*, px, size, AnyElement, App, Bounds, ContentMask, Context, Corners,
    CursorStyle, Div, FocusHandle, InputHandler, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    ModifiersChangedEvent, MouseButton, Pixels, Point, Stateful, UTF16Selection, Window,
};

#[cfg(target_os = "linux")]
use super::clipboard::{self, Request};
use super::compose::Composition;
use super::keys::{key_value, modifier_keys, passes, typed_characters};
use super::link::Link;
#[cfg(target_os = "linux")]
use super::protocol::{clipboard_flags, selection_state, ModifierList, MODIFIERS_PER_MESSAGE};
use super::protocol::{
    modifiers, FrameInfo, KeyAction, KeyValue, Pointer, PointerAction, ToProducer,
};
use super::EmbedProps;
use crate::tree::NodeSpec;
use crate::window::RootView;
#[cfg(target_os = "linux")]
use sumi::DmaBufImage;

/// The newest frame a producer sent.
#[derive(Clone)]
pub(crate) struct Frame {
    pub(crate) info: FrameInfo,
    pub(crate) image: FrameImage,
}

#[derive(Clone)]
pub(crate) enum FrameImage {
    #[cfg(target_os = "linux")]
    Gpu(Arc<DmaBufImage>),
    #[cfg(target_os = "macos")]
    Shared(super::iosurface::Surface),
    #[cfg(target_os = "macos")]
    Layer(u32),
    #[cfg(target_os = "windows")]
    Native(Arc<super::link::Lease>),
    #[cfg(not(target_os = "windows"))]
    Software(Arc<sumi::RenderImage>),
}

/// The embeds of a window, by id.
#[derive(Default)]
pub(crate) struct Embeds {
    embeds: HashMap<String, Rc<Embed>>,
    next_serial: u32,
    #[cfg(target_os = "linux")]
    /// The embed whose offer each selection is, while it is (`clipboard.rs`).
    raw_owner: HashMap<sumi::SelectionKind, String>,
    #[cfg(target_os = "linux")]
    /// Whether the desktop's selections are watched for the embeds.
    watching: bool,
}

struct Embed {
    #[cfg(target_os = "macos")]
    layer: RefCell<Option<super::layer::Layer>>,
    link: Link,
    /// The keyboard: a press on the embed takes it, and keys go to the
    /// producer while it has it.
    focus: FocusHandle,
    /// The size and scale last told to the producer.
    told: Cell<Option<(u32, u32, u32)>>,
    /// The place on the desktop last told to a producer that asked for it.
    #[cfg(target_os = "macos")]
    told_place: Cell<Option<(f32, f32)>>,
    /// Where the embed was painted, for the pointer's position in it.
    bounds: Cell<Bounds<Pixels>>,
    /// The buffer painted last, and one to release on the next paint.
    painted: Cell<Option<u64>>,
    releasing: Cell<Option<u64>>,
    // Only one software frame needs an atlas tile across repaints.
    #[cfg(not(target_os = "windows"))]
    software: RefCell<Option<Arc<sumi::RenderImage>>>,
    /// The renderer couldn't import a buffer (said once).
    refused: Cell<bool>,
    /// Errors said once each.
    said: RefCell<Option<String>>,
    /// The modifier keys the producer was told are down.
    held: Cell<u32>,
    /// Whether the producer was last told it has the keyboard.
    told_focused: Cell<bool>,
    /// The composition the producer was told to show, while an input
    /// method composes in it (`compose.rs`).
    composition: RefCell<Composition>,
    /// The caret last told to the input method, in window coordinates.
    caret_told: Cell<Option<Bounds<Pixels>>>,
}

impl Embeds {
    /// A patch is applied before paint retires old connections. Only the
    /// same page on the same socket may keep the keyboard.
    pub(crate) fn holds_focus(&self, window: &Window, tree: &crate::patch::Document) -> bool {
        let Some((id, embed)) = self.embeds.iter().find(|(_, e)| e.focus.is_focused(window)) else {
            return false;
        };
        matches!(tree.find(id), Some(NodeSpec::Embed { props }) if props.socket == embed.link.path)
    }

    fn get_or_open(&mut self, props: &EmbedProps, cx: &mut Context<RootView>) -> Rc<Embed> {
        if let Some(embed) = self.embeds.get(&props.id) {
            if embed.link.path == props.socket {
                return Rc::clone(embed);
            }
        }
        #[cfg(target_os = "linux")]
        self.watch_selections(cx);
        let (wake_tx, mut wake_rx) = futures::channel::mpsc::unbounded::<()>();
        cx.spawn(async move |this, cx| {
            while wake_rx.next().await.is_some() {
                // The window may be gone: nothing left to paint.
                let served = this.update(cx, |_view, cx| {
                    #[cfg(target_os = "linux")]
                    _view.embeds.serve_clipboard(cx);
                    cx.notify();
                });
                if served.is_err() {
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
            #[cfg(target_os = "macos")]
            told_place: Cell::default(),
            bounds: Cell::new(Bounds::default()),
            painted: Cell::new(None),
            releasing: Cell::new(None),
            #[cfg(target_os = "macos")]
            layer: RefCell::new(None),
            #[cfg(not(target_os = "windows"))]
            software: RefCell::new(None),
            refused: Cell::new(false),
            said: RefCell::new(None),
            held: Cell::new(0),
            told_focused: Cell::new(false),
            composition: RefCell::new(Composition::default()),
            caret_told: Cell::new(None),
        });
        self.embeds.insert(props.id.clone(), Rc::clone(&embed));
        embed
    }

    #[cfg(target_os = "linux")]
    /// Tells every embed when a selection changes hands, once per window.
    fn watch_selections(&mut self, cx: &mut Context<RootView>) {
        if std::mem::replace(&mut self.watching, true) {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<(sumi::SelectionKind, bool)>();
        cx.on_raw_selection_changed(move |selection, ours| {
            let _ = tx.unbounded_send((selection, ours));
        });
        cx.spawn(async move |this, cx| {
            while let Some((selection, ours)) = rx.next().await {
                let told =
                    this.update(cx, |view, _| view.embeds.selection_changed(selection, ours));
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    #[cfg(target_os = "linux")]
    /// `selection` changed: its owner embed is told its offer is out, every
    /// other that another program's is.
    fn selection_changed(&mut self, selection: sumi::SelectionKind, ours: bool) {
        if !ours {
            self.raw_owner.remove(&selection);
        }
        let owner = self.raw_owner.get(&selection);
        for (id, embed) in &self.embeds {
            let state = if owner == Some(id) {
                selection_state::OURS
            } else {
                selection_state::ANOTHERS
            };
            embed.link.send(&ToProducer::Selection {
                selection: clipboard::selection_value(selection),
                state,
            });
        }
    }

    #[cfg(target_os = "linux")]
    /// Serves what the embeds asked of the clipboard (`clipboard.rs`).
    fn serve_clipboard(&mut self, cx: &mut App) {
        for (id, embed) in &self.embeds {
            for request in embed.link.take_clipboard() {
                let offered = match &request {
                    Request::Offer { selection, .. } => Some(*selection),
                    _ => None,
                };
                let published = clipboard::serve(request, cx);
                match (offered, published) {
                    (Some(selection), Some(true)) => {
                        self.raw_owner.insert(selection, id.clone());
                    }
                    (Some(selection), Some(false)) => embed.link.send(&ToProducer::Selection {
                        selection: clipboard::selection_value(selection),
                        state: selection_state::REFUSED,
                    }),
                    _ => {}
                }
            }
        }
    }

    /// Gives embed `id` the keyboard, as a press on it does: the others
    /// are told they lost it (with their held modifiers let go) and it is
    /// told it has it (the driver's `focus` line, `focus/driver.rs`). False
    /// when no embed is named `id`.
    pub(crate) fn focus(&self, id: &str, window: &mut Window, cx: &mut App) -> bool {
        let Some(embed) = self.embeds.get(id) else {
            return false;
        };
        for (other, lost) in &self.embeds {
            if other != id {
                lost.lose_keyboard();
            }
        }
        window.focus(&embed.focus, cx);
        embed.tell_focused(true);
        true
    }

    /// Tells every embed it lost the keyboard, with its held modifiers let
    /// go: the driver gives it to a field or a view (`focus/driver.rs`).
    pub(crate) fn lose_keyboard(&self) {
        for embed in self.embeds.values() {
            embed.lose_keyboard();
        }
    }

    /// Takes the keyboard from embed `id` when it has it, telling its
    /// producer so (the driver's `blur` line); the caller gives it to the
    /// window. False when `id` is no embed with the keyboard.
    pub(crate) fn blur(&self, id: &str, window: &Window) -> bool {
        match self.embeds.get(id) {
            Some(embed) if embed.focus.is_focused(window) => {
                embed.lose_keyboard();
                true
            }
            _ => false,
        }
    }

    /// The embeds whose producers were last told they have the keyboard.
    #[cfg(test)]
    pub(crate) fn told_focused(&self) -> Vec<&str> {
        let mut told: Vec<&str> = self
            .embeds
            .iter()
            .filter(|(_, embed)| embed.told_focused.get())
            .map(|(id, _)| id.as_str())
            .collect();
        told.sort_unstable();
        told
    }

    /// The embed with the keyboard, if one has it.
    #[cfg(test)]
    pub(crate) fn focused(&self, window: &Window) -> Option<&str> {
        self.embeds
            .iter()
            .find(|(_, embed)| embed.focus.is_focused(window))
            .map(|(id, _)| id.as_str())
    }

    /// Closes connections only when their embeds leave the tree. A frame
    /// may omit an embed that is temporarily out of view.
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

    /// Tells a producer that asked where it is on the desktop, once per place.
    /// A window moves without painting, so a press and a key say it first.
    #[cfg(target_os = "macos")]
    fn place(&self, window: &Window) {
        if !self.link.watches_place() {
            return;
        }
        let place = super::place::on_desktop(window, self.bounds.get().origin);
        if place.is_some() && self.told_place.replace(place) != place {
            if let Some((x, y)) = place {
                self.link.send(&ToProducer::Place { x, y });
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn place(&self, _window: &Window) {}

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

    /// Tells the producer it no longer has the keyboard.
    fn lose_keyboard(&self) {
        // The page would otherwise think a key it no longer hears is held.
        self.modifiers(0);
        self.tell_focused(false);
    }

    /// Tells the producer whether it has the keyboard.
    fn tell_focused(&self, focused: bool) {
        self.told_focused.set(focused);
        self.link.send(&ToProducer::Focus { focused });
    }

    fn say_once(&self, message: String) {
        let mut said = self.said.borrow_mut();
        if said.as_deref() != Some(message.as_str()) {
            #[cfg(not(target_os = "windows"))]
            eprintln!("[mirin-metal] embed {}: {message}", self.link.path);
            #[cfg(target_os = "windows")]
            eprintln!("[mirin-metal] embed: {message}");
            *said = Some(message);
        }
    }

    /// Sends what an input method's edit makes of the composition.
    fn input_method(&self, edit: impl FnOnce(&mut Composition) -> Vec<ToProducer>) {
        let messages = edit(&mut self.composition.borrow_mut());
        for message in &messages {
            self.link.send(message);
        }
    }

    /// Sends a key the embed got while it has the keyboard.
    fn key(&self, action: KeyAction, keystroke: &Keystroke, code: Option<u32>) {
        // A modifier held before the embed had the keyboard goes down first.
        self.modifiers(modifier_bits(&keystroke.modifiers));
        // The key that ends a composition (a compose sequence's last) types
        // its text in the composition's place.
        if action != KeyAction::Up && self.composition.borrow().is_composing() {
            if let Some(text) = keystroke
                .key_char
                .as_deref()
                .filter(|text| !text.is_empty())
            {
                self.input_method(|composition| composition.commit(text));
                return;
            }
        }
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
    #[cfg(target_os = "linux")]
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

    #[cfg(target_os = "linux")]
    /// Tells the producer which of the desktop's selections it may use
    /// (`clipboard.rs`); a host on a platform without them says nothing.
    fn announce_clipboard(&self, cx: &App) {
        let selections = cx.raw_selections();
        let flags = if selections.clipboard {
            clipboard_flags::CLIPBOARD
        } else {
            0
        } | if selections.primary {
            clipboard_flags::PRIMARY
        } else {
            0
        };
        if flags != 0 {
            self.link.send(&ToProducer::Clipboard { flags });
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
        #[cfg(target_os = "macos")]
        if self.link.new_peer() {
            self.told.set(None);
            self.told_place.set(None);
            self.painted.set(None);
        }
        self.place(window);
        if self.link.is_connected() && self.told.get() != Some(size) {
            #[cfg(target_os = "linux")]
            if self.told.get().is_none() {
                // A new connection: the layouts first, so the producer's
                // first buffers can use them, and the selections it may use.
                self.announce_modifiers(window);
                self.announce_clipboard(cx);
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
        #[cfg(target_os = "linux")]
        let (frame, gone) = self.link.take();
        #[cfg(not(target_os = "linux"))]
        let frame = self.link.take();
        #[cfg(target_os = "macos")]
        if !matches!(frame.as_ref().map(|f| &f.image), Some(FrameImage::Layer(_))) {
            self.layer.borrow_mut().take();
        }
        #[cfg(target_os = "linux")]
        for id in gone {
            window.release_dmabuf(id);
        }
        #[cfg(not(target_os = "windows"))]
        let previous_was_software = {
            let next = match frame.as_ref().map(|f| &f.image) {
                Some(FrameImage::Software(image)) => Some(Arc::clone(image)),
                _ => None,
            };
            let previous = self.software.replace(next.clone());
            if let Some(previous) = &previous {
                if !next.is_some_and(|current| Arc::ptr_eq(&current, previous)) {
                    let _ = window.drop_image(Arc::clone(previous));
                }
            }
            previous.is_some()
        };
        let Some(frame) = frame else {
            return;
        };
        // A frame drawn at another size than it was made for stretches the
        // page (round avatars turn into ovals): one made for the size before
        // a resize, or a slide, is drawn at its own size from the top left,
        // clipped to the box, until the producer's frame for this size comes.
        let draw = frame_bounds(bounds, scale, frame.info.width, frame.info.height);
        let corners = Corners::all(px(radius));
        let paint = |window: &mut Window| match &frame.image {
            #[cfg(target_os = "linux")]
            FrameImage::Gpu(image) => window.paint_dmabuf(draw, corners, image),
            #[cfg(target_os = "macos")]
            FrameImage::Layer(context) => {
                if super::layer::Layer::show(
                    &mut self.layer.borrow_mut(),
                    window,
                    bounds,
                    radius,
                    *context,
                )
                .is_none()
                {
                    return Ok(false);
                }
                window.paint_page_underlay(bounds, corners);
                Ok(true)
            }
            #[cfg(target_os = "macos")]
            FrameImage::Shared(image) => {
                image.paint(window, draw, corners);
                Ok(true)
            }
            #[cfg(target_os = "windows")]
            FrameImage::Native(lease) => {
                lease.paint(|surface| window.paint_windows_frame(draw, corners, surface))
            }
            #[cfg(not(target_os = "windows"))]
            FrameImage::Software(image) => window
                .paint_image(draw, draw, corners, Arc::clone(image), 0, false)
                .map(|()| true),
        };
        let painted = if draw == bounds {
            paint(window)
        } else {
            window.with_content_mask(Some(ContentMask { bounds }), paint)
        };
        match painted {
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
        // Shared macOS frames return a Mach right after GPU completion.
        #[cfg(target_os = "macos")]
        if !previous_was_software {
            self.painted.set(Some(buffer));
            return;
        }
        #[cfg(target_os = "windows")]
        self.painted.set(Some(buffer));
        #[cfg(not(target_os = "windows"))]
        match self.painted.replace(Some(buffer)) {
            Some(previous) if previous != buffer && previous_was_software => {
                // The host owns a snapshot. No GPU submission reads the
                // producer's memory, so there's no extra paint to wait for.
                self.link.send(&ToProducer::Release { buffer: previous });
            }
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

/// Where a frame `width` × `height` device pixels is drawn in an embed shown
/// in `bounds` at `scale`: the whole box when it was made for the box's size
/// (to a device pixel, as `Embed::paint` tells the producer), otherwise at
/// its own size from the box's top left, so it is never stretched.
fn frame_bounds(bounds: Bounds<Pixels>, scale: f32, width: u32, height: u32) -> Bounds<Pixels> {
    let wanted = |logical: Pixels| (f32::from(logical) * scale).round();
    let fits = |wanted: f32, got: u32| (wanted - got as f32).abs() <= 1.0;
    if fits(wanted(bounds.size.width), width) && fits(wanted(bounds.size.height), height) {
        return bounds;
    }
    // A Mac stream can be capped below Retina resolution.
    // Scale it up only when it has the viewport's aspect ratio (allow
    // rounding to even dimensions). A stale short frame stays short.
    #[cfg(target_os = "macos")]
    {
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        if w > 0.0 && h > 0.0 {
            let ratio = (width as f32 / w).min(height as f32 / h);
            if (w * ratio - width as f32).abs() <= 2.0 && (h * ratio - height as f32).abs() <= 2.0 {
                return bounds;
            }
        }
    }
    Bounds::new(
        bounds.origin,
        size(px(width as f32 / scale), px(height as f32 / scale)),
    )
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
            move |bounds, (), window, cx| {
                painter.paint(bounds, radius, window, cx);
                take_input_method(&painter, bounds, window, cx);
            },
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
        .on_mouse_down_out(move |_, _, _| blur.lose_keyboard())
        .on_any_mouse_down(move |event, window, cx| {
            window.focus(&focus.focus, cx);
            focus.tell_focused(true);
            down.place(window);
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
        .on_scroll(move |event, _window, _| {
            let delta = event.delta.pixel_delta(px(40.0));
            let (x, y) = wheel.local(event.position);
            let modifiers = modifier_bits(&event.modifiers);
            #[cfg(target_os = "macos")]
            let modifiers = if event.delta.precise() && wheel.layer.borrow().is_some() {
                modifiers | super::scroll::precise_flags(_window)
            } else {
                modifiers
            };
            wheel.link.send(&ToProducer::Scroll {
                x,
                y,
                dx: -f32::from(delta.x),
                dy: -f32::from(delta.y),
                modifiers,
            });
        })
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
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
            pressed.place(window);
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

/// While the embed has the keyboard and its producer takes text, the
/// window's input method (dead keys, compose, an IME) composes and types
/// through the embed; its candidates sit under the producer's caret.
fn take_input_method(embed: &Rc<Embed>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let text_input = embed.link.text_input();
    let Some(caret) = text_input.filter(|_| embed.focus.is_focused(window)) else {
        if text_input.is_some() {
            // The keyboard went elsewhere while the field still takes
            // text: what was composed stays, typed, as when an input method
            // lets go of it.
            embed.input_method(Composition::unmark);
        } else {
            // The producer stopped taking text and ended any composition
            // itself.
            embed.composition.borrow_mut().forget();
        }
        embed.caret_told.set(None);
        return;
    };
    let at = Bounds::new(
        point(bounds.origin.x + px(caret.x), bounds.origin.y + px(caret.y)),
        size(px(caret.width.max(1.0)), px(caret.height.max(1.0))),
    );
    window.handle_input(
        &embed.focus,
        EmbedInput {
            embed: Rc::clone(embed),
            caret: at,
        },
        cx,
    );
    if embed.caret_told.replace(Some(at)) != Some(at) {
        window.invalidate_character_coordinates();
    }
}

/// The embed's side of the window's input method for one frame.
struct EmbedInput {
    embed: Rc<Embed>,
    /// The producer's caret, in window coordinates.
    caret: Bounds<Pixels>,
}

/// The producer keeps its own text: the input method sees only the
/// composition, with the caret after it.
impl InputHandler for EmbedInput {
    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<UTF16Selection> {
        let end = self.embed.composition.borrow().len_utf16();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&mut self, _window: &mut Window, _cx: &mut App) -> Option<Range<usize>> {
        let composition = self.embed.composition.borrow();
        composition
            .is_composing()
            .then(|| 0..composition.len_utf16())
    }

    fn text_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<String> {
        None
    }

    fn replace_text_in_range(
        &mut self,
        _replacement_range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        _cx: &mut App,
    ) {
        self.embed
            .input_method(|composition| composition.commit(text));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut App,
    ) {
        self.embed.input_method(|composition| {
            composition.compose(new_text, new_selected_range.map(|range| range.end))
        });
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut App) {
        // What was composed stays, typed.
        self.embed.input_method(Composition::unmark);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        Some(self.caret)
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<usize> {
        None
    }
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

// A monotonic presentation timestamp relative to the first frame.
#[cfg(not(target_os = "linux"))]
fn monotonic_ns() -> u64 {
    use std::time::Instant;
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Now on `CLOCK_MONOTONIC`, the clock producers time frames on (Chromium's
/// `base::TimeTicks` on Linux).
#[cfg(target_os = "linux")]
fn monotonic_ns() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    u64::try_from(now.tv_sec).unwrap_or(0) * 1_000_000_000 + u64::try_from(now.tv_nsec).unwrap_or(0)
}

#[cfg(test)]
mod frame_tests {
    use super::{frame_bounds, Link};
    use sumi::{point, px, size, Bounds};

    #[test]
    fn a_unit_test_link_drops_the_waker_on_the_test_thread() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let _link = Link::open(
            "/nonexistent/mirin-test-embed".into(),
            1,
            Box::new(move || {
                let _ = sender.send(());
            }),
        );
        assert_eq!(
            receiver.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_capped_stream_fills_the_viewport_while_a_short_startup_frame_does_not() {
        let bounds = Bounds::new(point(px(250.0), px(8.0)), size(px(1022.0), px(804.0)));
        assert_eq!(frame_bounds(bounds, 2.0, 1022, 804), bounds);
        assert_eq!(frame_bounds(bounds, 2.0, 2044, 691).size.height, px(345.5));
    }

    #[test]
    fn a_frame_is_never_stretched() {
        for scale in [1.0_f32, 1.75, 2.0] {
            let bounds = Bounds::new(point(px(250.0), px(8.0)), size(px(1388.0), px(937.0)));
            let (w, h) = (
                (1388.0 * scale).round() as u32,
                (937.0 * scale).round() as u32,
            );
            // Made for the box (or a device pixel off): the whole box.
            assert_eq!(frame_bounds(bounds, scale, w, h), bounds);
            assert_eq!(frame_bounds(bounds, scale, w + 1, h - 1), bounds);
            // Made for the size before a resize: its own size, from the top left, so a
            // round avatar stays round (width and height scale the same).
            for (fw, fh) in [(w - 300, h), (w + 200, h - 100), (w, h + 40)] {
                let drawn = frame_bounds(bounds, scale, fw, fh);
                assert_eq!(drawn.origin, bounds.origin);
                let (sx, sy) = (
                    f32::from(drawn.size.width) * scale / fw as f32,
                    f32::from(drawn.size.height) * scale / fh as f32,
                );
                assert!(
                    (sx - 1.0).abs() < 1e-4 && (sy - 1.0).abs() < 1e-4,
                    "{scale}x {fw}x{fh}"
                );
            }
        }
    }
}
