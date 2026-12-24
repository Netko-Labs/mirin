//! Events out of the native UI, back to the driver — the return half of the
//! React Native-like loop (driver state → tree in, interactions → events out).

use std::sync::mpsc;

use crate::answer::Answers;
use crate::scroll::ScrollPosition;
use crate::sim::{LayoutMap, LayoutNode};
use crate::titlebar::Chrome;

/// An interaction event emitted by a rendered node.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeUiEvent {
    /// The `id` prop of the node that emitted the event.
    pub node_id: String,
    pub kind: EventKind,
    /// The node's painted bounds when the event fired, so drivers can anchor
    /// popups to the element that was pressed or hovered.
    pub bounds: Option<LayoutNode>,
}

/// A display was added, removed or had its properties changed.
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DisplayChange {
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EventKind {
    /// The host's display list or a connected display's properties changed.
    DisplayChange { id: u64, kind: DisplayChange },
    /// The OS reports that it is preparing to sleep.
    SystemSleep,
    /// The OS reports that it has woken.
    SystemWake,
    /// A correlated response to the driver's desktop request.
    Desktop(crate::DesktopReply),
    /// The user activated a notification submitted by this request.
    Notification { id: u64 },
    /// The OS activated a global shortcut registered by this host.
    GlobalShortcut { id: String },
    /// An enabled command from the menu installed by this request.
    ApplicationMenu { revision: u64, id: String },
    /// The user activated the host's tray icon.
    Tray,
    /// The user chose Quit from this host's tray menu.
    TrayQuit,
    /// A `view` with `onPress` was clicked (or pressed from the keyboard),
    /// with the modifiers held.
    Press(Modifiers),
    /// An `input`'s buffer changed; carries the full new value, its hash
    /// (`text_hash`) and the hash of the text the edit was made on
    /// (`base_hash`): a driver whose app has since replaced that text
    /// knows the value is not an edit of its own. `None` when the host
    /// can't say (the field was not reporting changes until now).
    Change {
        value: String,
        base_hash: Option<u32>,
        text_hash: u32,
    },
    /// An `input` was submitted (Enter, or Ctrl/Cmd+Enter when multiline).
    Submit { value: String },
    /// A navigation key in an `input` with `onKey`: Escape, ArrowUp, ArrowDown.
    Key { value: String },
    /// An `input` with `onSelection` has a new caret or selection: UTF-16
    /// offsets into its text, `start <= end` (equal: the caret, nothing
    /// selected), and which text that is (`text_hash` of it): a driver that
    /// has since replaced the text knows the offsets are not into its value.
    Selection {
        start: usize,
        end: usize,
        text_hash: u32,
    },
    /// A press on a styled run of an `input` that takes presses (`runs.rs`):
    /// the run's index in `runs`, the UTF-16 offset nearest the pointer, and
    /// the modifiers held. The caret didn't move.
    RunPress {
        run: usize,
        offset: usize,
        modifiers: Modifiers,
    },
    /// Reply to a `layout` simulation query (node id is `"root"`).
    Layout { nodes: Vec<LayoutNode> },
    /// The pointer entered (`true`) or left (`false`) a `view` with `onHover`.
    Hover { hovered: bool },
    /// Pointer down on a `view` with `onPointer`, then every move and the
    /// release until the button goes up. Window coordinates plus the node's
    /// painted bounds, so the driver can compute relative positions, and the
    /// modifiers held: a modifier that changes while the button is down
    /// sends a move where the pointer is (`pointer.rs`).
    Pointer {
        phase: PointerPhase,
        x: f32,
        y: f32,
        bounds: Option<LayoutNode>,
        modifiers: Modifiers,
    },
    /// Right-click on a `view` with `onContextMenu`, in window coordinates,
    /// with the modifiers held; on an `input` with `onContextMenu`, also the
    /// UTF-16 offset nearest the pointer (where a left click would put the
    /// caret; the caret doesn't move).
    ContextMenu {
        x: f32,
        y: f32,
        modifiers: Modifiers,
        offset: Option<usize>,
    },
    /// A key went down in a `view` with `onKeyDown`.
    KeyDown(KeyDown),
    /// A key no focused control took, for the `view` with `onWindowKey`
    /// (`focus/`); Ctrl+V carries the clipboard's text.
    WindowKey {
        key: KeyDown,
        pasted: Option<String>,
    },
    /// The compositor says the window is out of sight (`false`: minimized,
    /// on another desktop) or seen again (`true`); node id is `"root"`.
    Visibility { visible: bool },
    /// A text field took the keyboard (`true`) or none has it any more
    /// (`false`); node id is `"root"`. An app whose menus have shortcuts
    /// hands a field the text keys (Select All, Copy) while one has it.
    Typing { typing: bool },
    /// A field or `focusable` view with `onFocusChange` took the keyboard
    /// (`focused`) or let it go, or, while it has it, the ring came or went
    /// (`visible`: the keyboard moved it there last; `focus/report.rs`).
    Focus { focused: bool, visible: bool },
    /// A screen reader asked a view with `onAccessAction` to raise
    /// (`increment`) or lower (`decrement`) its value (`value`).
    AccessAction { action: AccessAction },
    /// The wheel or touchpad scrolled over a `view` with `onWheel`, in lines.
    Wheel { dx: f32, dy: f32 },
    /// A scroll view with `onScroll` stands somewhere else (`scroll.rs`).
    Scroll(ScrollPosition),
    /// An `image` with `onError` could not be drawn: why, in a few words.
    ImageError { reason: String },
    /// A `view` with `onLayout` was painted with new bounds (in `bounds`).
    Resize,
    /// Files dragged over a `view` with `onDrop` (enter, over, leave), or
    /// dropped on it, in window coordinates, with the keyboard's modifiers.
    Drop(DropEvent),
    /// A drag a `dragFiles` view started is over: `dropped` when a target
    /// took it, false when it was cancelled or refused (`drag.rs`).
    DragEnd { dropped: bool },
    /// The window's chrome: its effective title bar style and the area the
    /// compositor's window controls cover. Sent when the window opens and on
    /// every change (node id is `"root"`).
    Chrome(Chrome),
    /// The window's glass (node id is `"root"`): whether the compositor
    /// draws its `material` views' panes, and the colour behind the first
    /// one (`#rrggbb`, none until it says), so words on the glass lean to
    /// it. Sent when either changes.
    Glass {
        drawing: bool,
        tone: Option<String>,
        untinted: bool,
    },
    /// The window became the active one, or stopped being it (node id is
    /// `"root"`): a selection in a window without focus turns neutral. Sent
    /// on each change; a window opens inactive until the platform says.
    Active { active: bool },
    /// The window's appearance, light or dark, as the platform says it
    /// (node id is `"root"`): the desktop's colour scheme on Linux (the
    /// xdg-desktop-portal setting), the window's `NSAppearance` on macOS,
    /// the system's app mode on Windows. Sent as the window opens and on
    /// each change.
    Appearance { dark: bool },
    /// The window's scale factor, device pixels per point (node id is
    /// `"root"`): 1, 1.75, 2… Sent with the window's first frame and on
    /// each change (the window moved to a screen of another scale, or the
    /// screen's changed), so a driver can draw a line one device pixel wide.
    Scale { scale: f32 },
    /// A newly opened window painted its first frame (node id is `"root"`),
    /// so a driver can time an open; sent once per open.
    Frame,
    /// The answer to a `settle` simulation (node id is `"root"`): the
    /// window has settled (`quiet`), or still waited for a frame when the
    /// host gave up waiting. With `MIRIN_METAL_TRACE_SCENE`, `scene` is the
    /// digest of the last frame drawn, and under a check `frames` is a
    /// digest of every frame drawn to settle, in order (none: `"0"`).
    Settled {
        quiet: bool,
        scene: Option<String>,
        frames: Option<String>,
    },
    /// A patch didn't apply (`patch/`): the host asks the driver for the
    /// whole tree, and drops patches until it comes (node id is `"root"`).
    Resync { reason: String },
    /// Something outside asked the window to close (the close control, a
    /// shell's close or quit) and the window stayed, because the driver
    /// asked to answer closes itself (`ask_to_close`; node id is `"root"`).
    CloseRequest,
}

/// One key press for a view with `onKeyDown`: GPUI's key name ("a",
/// "enter", "left", "f5"), the text it types if any, and the modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyDown {
    pub key: String,
    pub text: Option<String>,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub platform: bool,
    pub repeat: bool,
}

/// What a screen reader asks of a value: one step up or down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessAction {
    Increment,
    Decrement,
}

impl AccessAction {
    pub fn name(self) -> &'static str {
        match self {
            AccessAction::Increment => "increment",
            AccessAction::Decrement => "decrement",
        }
    }
}

/// The modifier keys held during a press: Super is `platform`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub platform: bool,
}

impl From<sumi::Modifiers> for Modifiers {
    fn from(modifiers: sumi::Modifiers) -> Self {
        Self {
            shift: modifiers.shift,
            ctrl: modifiers.control,
            alt: modifiers.alt,
            platform: modifiers.platform,
        }
    }
}

/// Files over, or dropped on, a view with `onDrop`.
#[derive(Debug, Clone, PartialEq)]
pub struct DropEvent {
    pub phase: DropPhase,
    pub x: f32,
    pub y: f32,
    pub paths: Vec<String>,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPhase {
    Enter,
    Over,
    Leave,
    Drop,
}

impl DropPhase {
    pub fn name(self) -> &'static str {
        match self {
            DropPhase::Enter => "enter",
            DropPhase::Over => "over",
            DropPhase::Leave => "leave",
            DropPhase::Drop => "drop",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    /// A move with no button held, to a `pointerHover` view (`pointer.rs`).
    Hover,
}

impl PointerPhase {
    pub fn name(self) -> &'static str {
        match self {
            PointerPhase::Down => "down",
            PointerPhase::Move => "move",
            PointerPhase::Up => "up",
            PointerPhase::Hover => "hover",
        }
    }
}

impl EventKind {
    /// Wire name used by the stdio host and the TypeScript side.
    pub fn name(&self) -> &'static str {
        match self {
            EventKind::Press(_) => "press",
            EventKind::Desktop(_) => "desktop",
            EventKind::DisplayChange { .. } => "displayChange",
            EventKind::SystemSleep => "systemSleep",
            EventKind::SystemWake => "systemWake",
            EventKind::Notification { .. } => "notification",
            EventKind::GlobalShortcut { .. } => "globalShortcut",
            EventKind::ApplicationMenu { .. } => "applicationMenu",
            EventKind::Tray | EventKind::TrayQuit => "tray",
            EventKind::Change { .. } => "change",
            EventKind::Submit { .. } => "submit",
            EventKind::Key { .. } => "key",
            EventKind::Selection { .. } => "selection",
            EventKind::RunPress { .. } => "runpress",
            EventKind::Layout { .. } => "layout",
            EventKind::Hover { .. } => "hover",
            EventKind::Pointer { .. } => "pointer",
            EventKind::ContextMenu { .. } => "contextmenu",
            EventKind::KeyDown(_) => "keydown",
            EventKind::WindowKey { .. } => "windowkey",
            EventKind::Visibility { .. } => "visibility",
            EventKind::Typing { .. } => "typing",
            EventKind::Focus { .. } => "focus",
            EventKind::AccessAction { .. } => "accessaction",
            EventKind::Wheel { .. } => "wheel",
            EventKind::Scroll(_) => "scroll",
            EventKind::ImageError { .. } => "imageerror",
            EventKind::Resize => "resize",
            EventKind::Drop(_) => "drop",
            EventKind::DragEnd { .. } => "dragend",
            EventKind::Chrome(_) => "chrome",
            EventKind::Glass { .. } => "glass",
            EventKind::Active { .. } => "active",
            EventKind::Appearance { .. } => "appearance",
            EventKind::Scale { .. } => "scale",
            EventKind::Frame => "frame",
            EventKind::Settled { .. } => "settled",
            EventKind::CloseRequest => "close-request",
            EventKind::Resync { .. } => "resync",
        }
    }

    pub fn value(&self) -> Option<&str> {
        match self {
            EventKind::Press(_)
            | EventKind::Desktop(_)
            | EventKind::DisplayChange { .. }
            | EventKind::SystemSleep
            | EventKind::SystemWake
            | EventKind::Notification { .. }
            | EventKind::GlobalShortcut { .. }
            | EventKind::ApplicationMenu { .. }
            | EventKind::Tray
            | EventKind::TrayQuit
            | EventKind::Selection { .. }
            | EventKind::RunPress { .. }
            | EventKind::WindowKey { .. }
            | EventKind::Visibility { .. }
            | EventKind::Typing { .. }
            | EventKind::Focus { .. }
            | EventKind::Layout { .. }
            | EventKind::Hover { .. }
            | EventKind::Pointer { .. }
            | EventKind::ContextMenu { .. }
            | EventKind::KeyDown(_)
            | EventKind::Wheel { .. }
            | EventKind::Scroll(_)
            | EventKind::Resize
            | EventKind::Drop(_)
            | EventKind::DragEnd { .. }
            | EventKind::Chrome(_)
            | EventKind::Glass { .. }
            | EventKind::Active { .. }
            | EventKind::Appearance { .. }
            | EventKind::Scale { .. }
            | EventKind::Frame
            | EventKind::Settled { .. }
            | EventKind::CloseRequest => None,
            EventKind::Change { value, .. }
            | EventKind::Submit { value }
            | EventKind::Key { value }
            | EventKind::ImageError { reason: value }
            | EventKind::Resync { reason: value } => Some(value),
            EventKind::AccessAction { action } => Some(action.name()),
        }
    }
}

/// A text's fingerprint, as a `selection` event carries it: 32-bit FNV-1a
/// over its UTF-16 code units, so a JavaScript driver hashes its strings the
/// same way (`charCodeAt`).
pub(crate) fn text_hash(text: &str) -> u32 {
    text.encode_utf16().fold(0x811c_9dc5, |hash: u32, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    })
}

/// Cloneable sender handed into render closures; dropped receivers are fine
/// (the UI outliving its driver just stops reporting).
#[derive(Clone)]
pub(crate) struct EventSender {
    tx: mpsc::Sender<NativeUiEvent>,
    layout: LayoutMap,
    pub(crate) answers: Answers,
}

impl EventSender {
    pub(crate) fn new(tx: mpsc::Sender<NativeUiEvent>, layout: LayoutMap) -> Self {
        Self {
            tx,
            layout,
            answers: Answers::default(),
        }
    }

    /// The channel the events go out on.
    pub(crate) fn sender(&self) -> mpsc::Sender<NativeUiEvent> {
        self.tx.clone()
    }

    pub(crate) fn press(&self, node_id: &str, modifiers: Modifiers) {
        self.send(node_id, EventKind::Press(modifiers));
    }

    pub(crate) fn window_key(&self, node_id: &str, key: KeyDown, pasted: Option<String>) {
        self.send(node_id, EventKind::WindowKey { key, pasted });
    }

    pub(crate) fn visibility(&self, visible: bool) {
        self.send("root", EventKind::Visibility { visible });
    }

    pub(crate) fn focus(&self, node_id: &str, focused: bool, visible: bool) {
        self.send(node_id, EventKind::Focus { focused, visible });
    }

    pub(crate) fn access_action(&self, node_id: &str, action: AccessAction) {
        self.send(node_id, EventKind::AccessAction { action });
    }

    pub(crate) fn typing(&self, typing: bool) {
        self.send("root", EventKind::Typing { typing });
    }

    /// A field's text is now `value`, an edit of the text hashing to
    /// `base_hash`; answers `value`'s own hash, the next edit's base.
    pub(crate) fn change(&self, node_id: &str, value: &str, base_hash: Option<u32>) -> u32 {
        let text_hash = text_hash(value);
        self.send(
            node_id,
            EventKind::Change {
                value: value.to_string(),
                base_hash,
                text_hash,
            },
        );
        text_hash
    }

    pub(crate) fn submit(&self, node_id: &str, value: &str) {
        self.send(
            node_id,
            EventKind::Submit {
                value: value.to_string(),
            },
        );
    }

    pub(crate) fn key(&self, node_id: &str, key: &str) {
        self.send(
            node_id,
            EventKind::Key {
                value: key.to_string(),
            },
        );
    }

    pub(crate) fn selection(&self, node_id: &str, (start, end): (usize, usize), text: &str) {
        self.send(
            node_id,
            EventKind::Selection {
                start,
                end,
                text_hash: text_hash(text),
            },
        );
    }

    pub(crate) fn run_press(&self, node_id: &str, run: usize, offset: usize, modifiers: Modifiers) {
        self.send(
            node_id,
            EventKind::RunPress {
                run,
                offset,
                modifiers,
            },
        );
    }

    pub(crate) fn key_down(&self, node_id: &str, key: KeyDown) {
        self.send(node_id, EventKind::KeyDown(key));
    }

    pub(crate) fn wheel(&self, node_id: &str, dx: f32, dy: f32) {
        self.send(node_id, EventKind::Wheel { dx, dy });
    }

    pub(crate) fn scroll(&self, node_id: &str, position: ScrollPosition) {
        self.send(node_id, EventKind::Scroll(position));
    }

    pub(crate) fn image_error(&self, node_id: &str, reason: &str) {
        self.send(
            node_id,
            EventKind::ImageError {
                reason: reason.to_string(),
            },
        );
    }

    pub(crate) fn hover(&self, node_id: &str, hovered: bool) {
        self.send(node_id, EventKind::Hover { hovered });
    }

    pub(crate) fn pointer(
        &self,
        node_id: &str,
        phase: PointerPhase,
        x: f32,
        y: f32,
        bounds: Option<LayoutNode>,
        modifiers: Modifiers,
    ) {
        self.send(
            node_id,
            EventKind::Pointer {
                phase,
                x,
                y,
                bounds,
                modifiers,
            },
        );
    }

    pub(crate) fn drop_event(&self, node_id: &str, event: DropEvent) {
        self.send(node_id, EventKind::Drop(event));
    }

    pub(crate) fn drag_end(&self, node_id: &str, dropped: bool) {
        self.send(node_id, EventKind::DragEnd { dropped });
    }

    pub(crate) fn resize(&self, node_id: &str) {
        self.send(node_id, EventKind::Resize);
    }

    pub(crate) fn context_menu(&self, node_id: &str, x: f32, y: f32, modifiers: Modifiers) {
        self.send(
            node_id,
            EventKind::ContextMenu {
                x,
                y,
                modifiers,
                offset: None,
            },
        );
    }

    /// A right press in a field with `onContextMenu`: where, and the offset nearest the pointer.
    pub(crate) fn field_menu(
        &self,
        node_id: &str,
        at: (f32, f32),
        offset: usize,
        modifiers: Modifiers,
    ) {
        self.send(
            node_id,
            EventKind::ContextMenu {
                x: at.0,
                y: at.1,
                modifiers,
                offset: Some(offset),
            },
        );
    }

    pub(crate) fn chrome(&self, chrome: Chrome) {
        self.send("root", EventKind::Chrome(chrome));
    }

    pub(crate) fn glass(&self, drawing: bool, tone: Option<u32>, untinted: bool) {
        let tone = tone.map(|rgb| format!("#{:06x}", rgb & 0xff_ffff));
        self.send(
            "root",
            EventKind::Glass {
                drawing,
                tone,
                untinted,
            },
        );
    }

    pub(crate) fn active(&self, active: bool) {
        self.send("root", EventKind::Active { active });
    }

    pub(crate) fn scale(&self, scale: f32) {
        self.send("root", EventKind::Scale { scale });
    }

    pub(crate) fn appearance(&self, appearance: sumi::WindowAppearance) {
        let dark = is_dark(appearance);
        self.send("root", EventKind::Appearance { dark });
    }

    pub(crate) fn frame(&self) {
        self.send("root", EventKind::Frame);
    }

    pub(crate) fn close_request(&self) {
        self.send("root", EventKind::CloseRequest);
    }

    pub(crate) fn layout(&self, nodes: Vec<LayoutNode>) {
        self.send("root", EventKind::Layout { nodes });
    }

    fn send(&self, node_id: &str, kind: EventKind) {
        self.answers.ask(&kind);
        let _ = self.tx.send(NativeUiEvent {
            node_id: node_id.to_string(),
            bounds: self.layout.node(node_id),
            kind,
        });
    }
}

/// Whether a platform appearance is a dark one (the vibrant ones too).
pub(crate) fn is_dark(appearance: sumi::WindowAppearance) -> bool {
    matches!(
        appearance,
        sumi::WindowAppearance::Dark | sumi::WindowAppearance::VibrantDark
    )
}

#[cfg(test)]
mod tests {
    use super::{is_dark, text_hash};

    #[test]
    fn the_dark_appearances_are_dark_and_the_light_ones_light() {
        use sumi::WindowAppearance;
        assert!(is_dark(WindowAppearance::Dark));
        assert!(is_dark(WindowAppearance::VibrantDark));
        assert!(!is_dark(WindowAppearance::Light));
        assert!(!is_dark(WindowAppearance::VibrantLight));
    }

    #[test]
    fn a_text_hashes_as_a_javascript_driver_hashes_its_string() {
        // FNV-1a over UTF-16 code units: the same numbers as `charCodeAt` gives.
        assert_eq!(text_hash(""), 2_166_136_261);
        assert_eq!(text_hash("a"), 3_826_002_220);
        assert_eq!(text_hash("1250"), 4_258_475_399);
        assert_eq!(text_hash("1,250"), 2_565_100_923);
        assert_eq!(text_hash("1 ÷ 0"), 260_320_369);
        // A character past the BMP is two code units, as in JavaScript.
        assert_eq!(text_hash("😀"), 3_409_036_472);
    }
}
