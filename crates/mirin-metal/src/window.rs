//! Window shell: open a GPU-rendered GPUI window that renders a driver-owned
//! element tree, applies streamed tree updates, keeps the editing state of
//! `input` nodes, and reports interaction events.
// conventions: >300 lines — the root view's state and its render; split when next touched

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use std::cell::RefCell;

use sumi::{prelude::*, App, Context, FocusHandle, ScrollHandle, SharedString, Window};

use crate::access::{Accessibility, Focused};
use crate::events::EventSender;
use crate::field::Field;
use crate::height::Heights;
use crate::ime::CaretReported;
use crate::list::VirtualList;
use crate::patch::{Applied, Document, PatchError, PatchOp, Touched};
use crate::pointer::capture_root;
use crate::render::{record_root_bounds, render_node};
use crate::scroll::ScrollCommand;
use crate::selection::SelectionState;
use crate::sim::{LayoutMap, SimCommand};
use crate::surface::Surface;
use crate::titlebar::TitleBar;
use crate::tree::{collect_inputs, collect_key_ids, collect_scroll_ids, NodeSpec};
use crate::value::sync_input;

#[cfg(test)]
mod idle_tests;

/// Options for the alpha native-UI window. All fields have sensible defaults.
#[derive(Debug, Clone)]
pub struct NativeUiOptions {
    pub title: SharedString,
    /// The app id compositors group windows by (a dock's icon, a taskbar
    /// entry); usually reverse-DNS, like the manifest `id`.
    pub app_id: Option<String>,
    pub width: f32,
    pub height: f32,
    /// Open as a layer-shell surface (a panel, a dock) or a session-lock
    /// surface instead of a window; see `parse_surface`. Either is
    /// transparent where the tree is, unless it says it is opaque
    /// (`Surface::is_opaque`).
    pub surface: Option<Surface>,
    /// `Unified` runs the tree up to the window's top edge where the
    /// compositor supports it (see `titlebar.rs`); ignored for surfaces.
    pub title_bar: TitleBar,
    /// A close from outside (the compositor's close control, a shell's
    /// close or quit: `xdg_toplevel.close`) is not carried out but reported
    /// as `close-request` (`MIRIN_METAL_CLOSE=ask`): the driver answers by
    /// ending the host, or keeps the window and asks first. Windows only.
    pub ask_to_close: bool,
    /// The smallest size the person can make the window
    /// (`MIRIN_METAL_MIN_SIZE`, `xdg_toplevel.set_min_size`): an app whose
    /// layout stops working below it. None leaves it to the compositor.
    /// Windows only.
    pub min_size: Option<(f32, f32)>,
}

impl Default for NativeUiOptions {
    fn default() -> Self {
        Self {
            title: "mirin metal (alpha)".into(),
            app_id: None,
            width: 800.0,
            height: 600.0,
            surface: None,
            title_bar: TitleBar::Standard,
            ask_to_close: false,
            min_size: None,
        }
    }
}

/// What a driver sends to the window.
#[derive(Debug, Clone, PartialEq)]
pub enum DriverMessage {
    /// A correlated OS service or window command (`{"desktop": {...}}`).
    Desktop(crate::DesktopRequest),
    /// Replace the rendered tree (last write wins per tick).
    Tree(Box<NodeSpec>),
    /// Change the tree in place (`patch/`); patches apply in order, after
    /// the newest whole tree of the tick.
    Patch(Vec<PatchOp>),
    /// Simulate input or query layout (`sim.rs`).
    Sim(SimCommand),
    /// Unlock the session this lock surface locked, then quit
    /// (`{"unlock": true}`; the only way a lock surface unlocks).
    Unlock,
    /// Retitle the window (`{"title": "..."}`): what the compositor's title
    /// bar, the window switcher, and the taskbar show.
    Title(String),
    /// Resize the window (`{"size": {"width": W, "height": H}}`, logical
    /// px): an app growing to show a sidebar. The compositor may still
    /// decide otherwise (a zoomed or tiled window keeps its size).
    Size(f32, f32),
    /// Change the smallest the window may be made (`{"minSize": {"width":
    /// W, "height": H}}`, logical px; `MIRIN_METAL_MIN_SIZE` is the first):
    /// an app that needs more room while it shows more (a sidebar). It does
    /// not resize the window; send a size too.
    MinSize(f32, f32),
    /// Move a layer surface's exclusive zone (`{"exclusiveZone": N}`,
    /// logical px, -1 or more; the surface's `exclusiveZone` is the first):
    /// a panel whose row grew (a menu bar whose words grew), sent with its
    /// new `size`, which the host applies first. A window that is no layer
    /// surface has no zone and ignores it.
    ExclusiveZone(i32),
    /// Scroll a view to an offset, or a node into view (`{"scrollTo": …}`,
    /// `{"scrollIntoView": …}`; `scroll.rs`), after the trees sent before it.
    Scroll(ScrollCommand),
    /// Move the keyboard (`{"focus": …}`, `{"blur": …}`; `focus/driver.rs`),
    /// after the trees sent before it.
    Focus(crate::focus::FocusCommand),
    /// Turn Reduce Motion on or off for the host (`{"reduceMotion": true}`):
    /// pulsing views stand still while it is on (`pulse.rs`), and a caret
    /// blinks twice, hard, then stays (`caret/blink.rs`).
    ReduceMotion(bool),
    /// Turn the caret's blink on or off for the host (`{"caretBlink":
    /// false}`): off, every caret is steady (`caret/blink.rs`).
    CaretBlink(bool),
    /// Hide the window controls a unified title bar shows over the window,
    /// or show them again (`{"windowControls": false}`): an app whose
    /// sidebar, with the controls in its top row, hides. Kept across a
    /// resident host's hides; a window that is not unified ignores it.
    WindowControls(bool),
    /// Put the window controls' area at (x, y), window pixels from its
    /// top-left, or back where the platform puts it (`None`):
    /// `{"windowControlsOrigin": {"x": 12, "y": 8}}` or `null`. An app whose
    /// sidebar holds the controls in its first row, on the right or floating
    /// in. Kept across a resident host's hides; nothing where the platform
    /// can't (`Chrome::movable`).
    WindowControlsOrigin(Option<(f32, f32)>),
}

/// Renderer-owned editing state of one `input` node.
pub(crate) struct InputState {
    pub(crate) focus: FocusHandle,
    /// Its text, caret, select-all, and an input method's composition.
    pub(crate) field: Field,
    /// The driver's `value` the buffer was last synced from; a different value
    /// in a new tree resets the buffer (controlled-input semantics).
    pub(crate) synced_value: String,
    /// Buffers sent as `change` events that the driver hasn't echoed back
    /// yet, oldest first. A driver value matching one is that echo arriving
    /// late, not a reset: typing faster than the round trip must not lose
    /// keystrokes.
    pub(crate) echoes: VecDeque<String>,
    /// The driver's `revision` the buffer was last reset at.
    pub(crate) revision: u64,
    /// The hash of the text the driver last heard of or set (`value.rs`):
    /// what the next `change` says it was typed on. `None` while the field
    /// reports no changes.
    pub(crate) text_hash: Option<u32>,
    /// Set by the tree sync when the node is new and asked for `autofocus`.
    pub(crate) wants_focus: bool,
    /// Where the caret was last told to an input method (`ime.rs`).
    pub(crate) caret_reported: CaretReported,
    /// The selection: as drawn, being made with the pointer, and as the driver has it.
    pub(crate) selection: SelectionState,
    /// How far a one-line text is drawn shifted to keep the caret in view (`follow.rs`).
    pub(crate) scroll: Rc<std::cell::Cell<f32>>,
    /// The live subtree it was last drawn in (`RootView::live`).
    pub(crate) drawn_in: Option<sumi::EntityId>,
}

/// The root view: renders whatever tree the driver last sent.
pub(crate) struct RootView {
    /// The driver's tree, replaced whole or patched in place (`patch/`),
    /// with the generation each node last changed in. A frame shares it
    /// (`Document::tree`) only while it walks it.
    pub(crate) tree: Document,
    pub(crate) events: EventSender,
    pub(crate) inputs: HashMap<String, InputState>,
    /// Bounds of id'd nodes from the last paint, for simulated clicks.
    pub(crate) layout: LayoutMap,
    /// Node currently capturing the pointer (`onPointer`), until release.
    pub(crate) dragging: Option<String>,
    /// The current press landed in a `keepsFocus` view or in the focused
    /// field: whatever has the keyboard keeps it. Set in the capture phase,
    /// before the window's own capture listener reads it (`focus/`).
    pub(crate) press_keeps_focus: bool,
    /// The views the current presses belong to: the innermost with the
    /// handler (`press.rs`).
    pub(crate) claims: crate::press::Claims,
    /// A right press a `passRightPress` view took, until its view goes
    /// and it is sent on (`press.rs`).
    pub(crate) passing: Option<crate::press::PassedPress>,
    /// Scroll state of scrollable nodes, by id, for programmatic scrolling.
    pub(crate) scrolls: HashMap<String, ScrollHandle>,
    /// When each scrollable node last scrolled, for its auto-hiding scroll bar (`scrollbar.rs`).
    pub(crate) scroll_activity: HashMap<String, crate::scrollbar::Activity>,
    /// What the driver last heard of each scroll view with `onScroll` (`scroll.rs`).
    pub(crate) scroll_reports: HashMap<String, crate::scroll::Reports>,
    /// Nodes the driver asked into view, until a frame has drawn them (`scroll.rs`).
    pub(crate) reveals: Vec<crate::scroll::Reveal>,
    /// The tree's generation as the last frame rendered it.
    pub(crate) drawn_generation: u64,
    /// The images the driver was told could not be drawn (`media.rs`).
    pub(crate) image_errors: crate::media::ImageErrors,
    /// Set while rendering a child of a view that scrolls along its
    /// direction: the child keeps its length there (render.rs).
    pub(crate) keeps_length: bool,
    /// While a view's children are rendered: the group its texts' hover
    /// color follows, when it is theirs (`render/looks.rs`).
    pub(crate) text_group: Option<sumi::SharedString>,
    /// The styles of the views and texts that only draw (`render/boxes.rs`).
    pub(crate) boxes: crate::render::Boxes,
    /// Font and shape lookups shared by fixed-cell rows built in this frame.
    pub(crate) grid: crate::text_grid::Frame,
    /// Virtualized long lists, by id (`list.rs`).
    pub(crate) lists: HashMap<String, VirtualList>,
    /// Views that take raw keys (`onKeyDown`), by id.
    pub(crate) key_targets: HashMap<String, KeyTarget>,
    /// A left press on a view with `dragFiles`, and where: moving far enough
    /// with the button held starts the drag (`drag.rs`).
    pub(crate) drag_candidate: Option<(String, sumi::Point<sumi::Pixels>)>,
    /// The `onDrop` view files are being dragged over.
    pub(crate) drop_target: Option<String>,
    /// The `pointerHover` view, as of a tree generation (`pointer.rs`): found
    /// once per tree, not on every move.
    pub(crate) hover_view: (u64, Option<String>),
    /// Views with `heightTransitionMs`: the height each is painted at (`height.rs`).
    pub(crate) heights: Heights,
    /// Views with `transitionMs`: where each is drawn (`motion.rs`).
    pub(crate) motions: crate::motion::Motions,
    /// Until this window's first paint, which is reported (`frame`).
    first_frame: bool,
    #[cfg(target_os = "macos")]
    pub(crate) backdrop: crate::glass::Backdrop,
    /// AppKit's original unified window controls, before the driver moves them.
    #[cfg(target_os = "macos")]
    pub(crate) native_controls: Option<crate::titlebar::Controls>,
    #[cfg(target_os = "windows")]
    pub(crate) caption: Option<crate::titlebar::windows::Caption>,
    /// The scale factor last told to the driver (`scale`), so only a new one is said.
    said_scale: Option<f32>,
    /// The tree shown is the host's placeholder, not one the driver sent.
    placeholder: bool,
    /// A driver's tree has been painted (traced once: an open's time to content).
    content_painted: bool,
    /// The accessibility tree, published after each paint (`access/`); none when turned off.
    pub(crate) access: Option<Rc<RefCell<Accessibility>>>,
    /// Trims the heap once the window has gone quiet (`idle.rs`).
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    idle: crate::idle::IdleTrim,
    /// Which field or view the keyboard goes to with Tab and the arrows (`focus/`).
    pub(crate) focus: crate::focus::FocusState,
    /// The subtrees GPUI keeps across frames (`retain.rs`).
    pub(crate) boundaries: crate::retain::Boundaries,
    /// A frame that draws a few of them over the last one (`retain/over.rs`).
    pub(crate) over: crate::retain::over::Over,
    /// While a retained subtree is built: its group (`sim::LayoutMap`).
    pub(crate) group: Option<u64>,
    /// While a retained subtree that holds a field is built: what
    /// notifications name it by, for what changes in the field alone.
    pub(crate) live: Option<sumi::EntityId>,
    /// That of the field the caret was last drawn in.
    pub(crate) caret_in: Option<sumi::EntityId>,
    /// Views whose opacity loops, and the timer for their next step (`pulse.rs`).
    pub(crate) pulses: crate::pulse::Pulses,
    /// What other processes draw into this window, by node id (`embed.rs`).
    pub(crate) embeds: crate::embed::Embeds,
    /// The caret's blink (`caret/blink.rs`), and the timer for its next
    /// change while it holds shown or hidden.
    pub(crate) caret_blink: crate::caret::blink::Blink,
    pub(crate) caret_wake: crate::caret::wake::Wake,
}

/// A view with `onKeyDown`: its focus, and whether it still has to take it.
pub(crate) struct KeyTarget {
    pub(crate) focus: FocusHandle,
    pub(crate) wants_focus: bool,
}

impl RootView {
    /// A view showing `tree`; `placeholder` when it is the host's stand-in
    /// rather than the driver's.
    pub(crate) fn new(
        tree: Document,
        placeholder: bool,
        events: EventSender,
        layout: LayoutMap,
        cx: &mut App,
    ) -> Self {
        let mut view = Self {
            tree,
            events,
            inputs: HashMap::new(),
            layout,
            dragging: None,
            press_keeps_focus: false,
            claims: crate::press::Claims::default(),
            passing: None,
            scrolls: HashMap::new(),
            scroll_activity: HashMap::new(),
            scroll_reports: HashMap::new(),
            reveals: Vec::new(),
            drawn_generation: u64::MAX,
            image_errors: crate::media::ImageErrors::default(),
            embeds: crate::embed::Embeds::default(),
            keeps_length: false,
            text_group: None,
            boxes: Default::default(),
            grid: Default::default(),
            lists: HashMap::new(),
            key_targets: HashMap::new(),
            drag_candidate: None,
            drop_target: None,
            hover_view: (0, None),
            heights: Heights::default(),
            motions: crate::motion::Motions::default(),
            first_frame: true,
            #[cfg(target_os = "macos")]
            backdrop: Default::default(),
            #[cfg(target_os = "macos")]
            native_controls: None,
            #[cfg(target_os = "windows")]
            caption: None,
            said_scale: None,
            placeholder,
            content_painted: false,
            access: None,
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            idle: crate::idle::IdleTrim::default(),
            focus: crate::focus::FocusState::new(cx),
            boundaries: crate::retain::Boundaries::default(),
            over: Default::default(),
            group: None,
            live: None,
            caret_in: None,
            pulses: crate::pulse::Pulses::default(),
            caret_blink: crate::caret::blink::Blink::default(),
            caret_wake: Default::default(),
        };
        view.boundaries.sync(None, &view.tree, cx);
        view.focus.sync(&view.tree, cx);
        view.sync_inputs(cx);
        view.sync_key_targets(cx);
        crate::list::sync(&mut view.lists, &view.tree, None);
        view.heights.sync(&view.tree);
        view.motions.sync(&view.tree);
        view
    }

    /// Whether the platform has had this window paint its first frame: it
    /// is configured, at its size and scale factor.
    pub(crate) fn has_painted(&self) -> bool {
        !self.first_frame
    }

    /// Replace the tree and reconcile input state with it.
    pub(crate) fn set_tree(&mut self, tree: NodeSpec, cx: &mut App) {
        self.settle_rows();
        // A whole tree: retained subtrees are compared with the old one (retain.rs).
        self.boundaries.settle(&self.tree);
        let old = Rc::clone(self.tree.tree());
        self.tree.replace(tree);
        self.boundaries.sync(Some(&old), &self.tree, cx);
        self.placeholder = false;
        self.tree_changed(&Applied::everything(), Some(&old), cx);
    }

    /// Change the tree in place (`patch/`) and reconcile input state with
    /// it. On an error the document rolls back and the driver resends the tree.
    /// Whether it changed only what `notify_changed` may have drawn alone.
    pub(crate) fn apply_patch(
        &mut self,
        ops: Vec<PatchOp>,
        cx: &mut App,
    ) -> Result<bool, PatchError> {
        if !ops.iter().all(|op| matches!(op, PatchOp::Set { .. })) {
            self.settle_rows();
        }
        let applied = self.tree.apply(ops);
        let bumped = self
            .boundaries
            .sync_patch(&self.tree, applied.as_ref().ok(), cx);
        self.placeholder = false;
        match &applied {
            Ok(applied) if self.hold_changed(applied, bumped, cx) => {
                self.keep_hover_target(applied.touched);
                return Ok(true);
            }
            Ok(applied) => self.tree_changed(applied, None, cx),
            Err(_) => {
                // Rolled back: every generation is new, no node is.
                let old = Rc::clone(self.tree.tree());
                self.tree_changed(&Applied::everything(), Some(&old), cx)
            }
        }
        applied.map(|_| false)
    }

    /// Bring the renderer's own state (focus, fields, key views, lists,
    /// heights, scroll views) in line with the tree as it now is: the parts
    /// a change may concern (`touched`), each a walk of the whole tree, and
    /// the fields whose props changed.
    fn tree_changed(&mut self, applied: &Applied, old: Option<&NodeSpec>, cx: &mut App) {
        let touched = applied.touched;
        if touched.contains(Touched::FOCUS) {
            self.focus.sync(&self.tree, cx);
        }
        if touched.contains(Touched::INPUTS) {
            self.sync_inputs(cx);
        } else {
            self.sync_fields(applied, cx);
        }
        if touched.contains(Touched::KEYS) {
            self.sync_key_targets(cx);
        }
        self.keep_hover_target(touched);
        self.image_errors.prune(|id| self.tree.contains(id));
        // A list forgets the heights of rows that changed inside (its generation).
        let generation = self.tree.generation();
        if touched.contains(Touched::LISTS)
            || self
                .lists
                .keys()
                .any(|id| self.tree.subtree_generation(id) == generation)
        {
            crate::list::sync_patch(&mut self.lists, &self.tree, applied, old);
        }
        if touched.contains(Touched::HEIGHTS) {
            self.heights.sync(&self.tree);
            self.motions.sync(&self.tree);
        }
        if touched.contains(Touched::SCROLLS) {
            let mut ids = HashSet::new();
            collect_scroll_ids(&self.tree, &mut ids);
            self.scrolls.retain(|id, _| ids.contains(id));
            self.scroll_activity.retain(|id, _| ids.contains(id));
            self.scroll_reports.retain(|id, _| ids.contains(id));
        }
    }

    /// The fields whose props a patch changed.
    pub(crate) fn sync_fields(&mut self, applied: &Applied, cx: &mut App) {
        for id in &applied.fields {
            if let Some(NodeSpec::Input { props }) = self.tree.find(id) {
                sync_input(&mut self.inputs, &self.events, props, cx);
            }
        }
    }

    /// Create state for new inputs, reset buffers whose driver value changed,
    /// and drop state for inputs that left the tree.
    fn sync_inputs(&mut self, cx: &mut App) {
        let mut specs = Vec::new();
        collect_inputs(&self.tree, &mut specs);
        let mut seen = Vec::with_capacity(specs.len());
        for spec in specs {
            seen.push(spec.id.clone());
            sync_input(&mut self.inputs, &self.events, spec, cx);
        }
        self.inputs.retain(|id, _| seen.contains(id));
    }

    /// Focus handles for new `onKeyDown` views (each takes the keyboard once,
    /// when it appears); drop the ones that left the tree.
    fn sync_key_targets(&mut self, cx: &mut App) {
        let mut ids = Vec::new();
        collect_key_ids(&self.tree, &mut ids);
        for id in &ids {
            self.key_targets
                .entry(id.clone())
                .or_insert_with(|| KeyTarget {
                    focus: cx.focus_handle(),
                    wants_focus: true,
                });
        }
        self.key_targets.retain(|id, _| ids.contains(id));
    }

    /// Move focus from the field `from` to the next (`+1`) or previous
    /// (`-1`) field or focusable view in the Tab order (`focus/`), wrapping
    /// around. Tab / Shift+Tab.
    pub(crate) fn focus_neighbor(
        &mut self,
        from: &str,
        step: isize,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.tab_from(Some(from), step < 0, window, cx);
    }

    /// The field or key-taking view with the keyboard, and what is typed in a field.
    fn focused(&self, window: &Window) -> Option<Focused> {
        let field = self
            .inputs
            .iter()
            .find(|(_, state)| state.focus.is_focused(window));
        if let Some((id, state)) = field {
            return Some(Focused {
                id: id.clone(),
                text: Some(state.field.buffer.clone()),
                selection: Some(state.field.ends()),
            });
        }
        self.key_targets
            .iter()
            .find(|(_, target)| target.focus.is_focused(window))
            .map(|(id, _)| id.as_str())
            .or_else(|| self.focus.focused_view(window))
            .map(|id| Focused {
                id: id.to_owned(),
                text: None,
                selection: None,
            })
    }

    /// Bring the published accessibility tree in line with the tree and the
    /// bounds last painted (`access/`): after each paint, and when a screen
    /// reader starts listening.
    pub(crate) fn refresh_access(&self, window: &Window) {
        if let Some(access) = &self.access {
            access.borrow_mut().refresh(
                &self.tree,
                &self.layout,
                &|id| self.boundaries.group(id, &self.tree),
                self.focused(window),
                window.is_window_active(),
            );
        }
    }

    /// Painted last, after everything else: the frame's bounds are all
    /// recorded, so the layout finds what the frame no longer draws, and the
    /// accessibility tree is published with them.
    fn frame_end_canvas(&self, cx: &Context<Self>) -> sumi::AnyElement {
        // The view is read when the canvas paints: nothing of the tree is
        // held meanwhile (a share of it would make the next patch copy it).
        let view = cx.weak_entity();
        let layout = self.layout.clone();
        sumi::canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                layout.end_frame();
                if let Some(view) = view.upgrade() {
                    // Live subtrees are built after the view renders.
                    view.update(cx, |view, cx| {
                        view.caret_wake.set(view.caret_blink.end(), cx);
                    });
                    view.read(cx).refresh_access(window);
                }
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    /// A frame was drawn over the last one (`retain/over.rs`).
    pub(crate) fn frame_drawn_over(&self, window: &Window, cx: &App) {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        self.idle.frame_drawn(cx);
        #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
        let _ = cx;
        self.refresh_access(window);
    }

    /// Honour pending `autofocus` requests. Runs outside of rendering.
    pub(crate) fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut App) {
        self.focus_window_if_asked(window, cx);
        for target in self.key_targets.values_mut() {
            if target.wants_focus {
                target.wants_focus = false;
                window.focus(&target.focus, cx);
            }
        }
        // Several new fields asking at once: one wins, the same one every time (focus/order.rs).
        let asking: Vec<&str> = self
            .inputs
            .iter()
            .filter(|(_, state)| state.wants_focus)
            .map(|(id, _)| id.as_str())
            .collect();
        let chosen = self.focus.order.autofocus(&asking).map(str::to_owned);
        for state in self.inputs.values_mut() {
            state.wants_focus = false;
        }
        if let Some(state) = chosen.and_then(|id| self.inputs.get(&id)) {
            window.focus(&state.focus, cx);
        }
        self.settle_focus(window, cx);
    }
}

impl RootView {
    /// Tell the driver the window's scale factor (device pixels per point) when it is new: at
    /// the first frame, and when the window moves to a screen of another scale or the screen's
    /// scale changes. A frame is drawn after each, so checking at each frame costs a compare.
    fn say_scale(&mut self, scale: f32) {
        if self.said_scale != Some(scale) {
            self.said_scale = Some(scale);
            self.events.scale(scale);
        }
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The tree is immutable per frame; hold a reference so input state can
        // be read and listeners attached while walking it.
        let started = std::time::Instant::now();
        let counted = crate::counters::read();
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        self.idle.frame_drawn(cx);
        // By where the last frame painted them, before this one moves anything.
        self.reveal_pending(window);
        self.settle_rows();
        self.layout.begin_frame();
        self.layout.set_scale(window.scale_factor());
        self.say_scale(window.scale_factor());
        if self.drop_target.is_some() && !cx.has_active_drag() {
            self.files_gone(window);
        }
        let tree = Rc::clone(self.tree.tree());
        self.text_group = None;
        self.grid = Default::default();
        self.pulses.begin(cx.background_executor().now());
        self.caret_blink.begin();
        #[cfg(target_os = "macos")]
        crate::glass::update_backdrop(self, window);
        let content = render_node(&tree, self, window, cx);
        self.embeds.keep(&tree);
        self.pulses.schedule(cx);
        record_root_bounds(&self.layout, &self.events, &tree, window.viewport_size());
        let render_ms = started.elapsed().as_secs_f64() * 1000.0;
        let root = crate::focus::key_root(capture_root(content, cx), self, cx);
        self.report_typing(window);
        self.report_focus(window);
        let first = std::mem::take(&mut self.first_frame);
        if first {
            crate::retain::over::begin(window, cx);
        }
        // The first frame with the driver's tree in it: what a person
        // opening the app first sees of it (traced).
        let first_content = !self.placeholder && !self.content_painted;
        self.content_painted |= first_content;
        let frame_end = self.frame_end_canvas(cx);
        let surface = sumi::div().size_full().child(root);
        #[cfg(target_os = "windows")]
        let surface = surface.children(
            self.caption
                .as_ref()
                .filter(|caption| caption.visible && !window.is_fullscreen())
                .map(|caption| caption.draw(window, &tree)),
        );
        if !first && !crate::trace::enabled() {
            return surface.child(frame_end).into_any_element();
        }
        // Painted last, so its paint callback marks the end of GPUI's layout,
        // prepaint, and paint for this frame: the trace's timing, and a new
        // window's first frame (`{"type":"frame"}`, for a driver timing an open).
        let size = window.viewport_size();
        let events = self.events.clone();
        let layout = self.layout.clone();
        let marker = sumi::canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                // Part of the frame the trace times (the canvas after this
                // one finds it done).
                layout.end_frame();
                if first {
                    events.frame();
                }
                if first || first_content {
                    crate::trace::log(format_args!(
                        "first {} frame painted, {:.0}ms after the host started",
                        if first_content {
                            "content"
                        } else {
                            "placeholder"
                        },
                        crate::trace::since_start_ms()
                    ));
                }
                trace_scale(window.scale_factor());
                // Under a check a `settled` event says what the settled frame
                // drew (`drive.rs`): the frames on the way there (an
                // animation's) are not each described, which costs more
                // than drawing them. A dump still has every frame.
                let traced =
                    scene_traced().filter(|dump| dump.is_some() || !crate::check::enabled());
                if let Some(dump) = traced {
                    // For a check that two hosts draw the same (`layout-check --scene`).
                    let digest = window.scene_digest();
                    crate::trace::log(format_args!("scene {digest:016x}"));
                    if let Some(path) = dump {
                        dump_scene(path, digest, &window.scene_drawn());
                    }
                }
                let drawn = crate::retain::take_counts();
                // With `--features profiling`: what the frame ran, whatever
                // else the machine was doing (`counters.rs`).
                let ran = crate::counters::read()
                    .zip(counted)
                    .map(|(now, before)| now.since(before))
                    .unwrap_or_default();
                crate::trace::log(format_args!(
                    "render {:.0}x{:.0} took {render_ms:.2}ms, frame {:.2}ms, \
                     retained subtrees {} built, {} redrawn ({} apart), {} reused, {} moved, \
                     {} skipped{ran}",
                    f32::from(size.width),
                    f32::from(size.height),
                    started.elapsed().as_secs_f64() * 1000.0,
                    drawn.built,
                    drawn.redrawn,
                    sumi::take_built_apart(),
                    drawn.reused,
                    drawn.moved,
                    drawn.skipped,
                ));
            },
        )
        .absolute()
        .size_0();
        surface.child(marker).child(frame_end).into_any_element()
    }
}

/// Trace the scale factor frames are drawn at when it is not the last one
/// traced: what a benchmark at another scale ran at (`MIRIN_METAL_SCALE`).
fn trace_scale(scale: f32) {
    static TRACED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if TRACED.swap(scale.to_bits(), std::sync::atomic::Ordering::Relaxed) != scale.to_bits() {
        crate::trace::log(format_args!("scale factor {scale}"));
    }
}

/// Whether each frame's trace says what it drew (`MIRIN_METAL_TRACE_SCENE=1`,
/// with `MIRIN_METAL_TRACE=1`): a digest of the scene's primitives and
/// hitboxes, for comparing two hosts. Any other value is a file every
/// frame's primitives and hitboxes are appended to as well (the inner
/// `Some`), for finding what differs. With `MIRIN_METAL_TRACE_SCENE_GLYPHS=1`
/// it also says which subpixel variant each glyph is drawn as (a host from
/// before that ignores it, so compare such a trace only with another).
pub(crate) fn scene_traced() -> Option<Option<&'static std::path::Path>> {
    static TRACED: std::sync::OnceLock<Option<Option<std::path::PathBuf>>> =
        std::sync::OnceLock::new();
    TRACED
        .get_or_init(|| {
            let value = std::env::var("MIRIN_METAL_TRACE_SCENE").ok()?;
            if std::env::var("MIRIN_METAL_TRACE_SCENE_GLYPHS").is_ok_and(|glyphs| glyphs == "1") {
                sumi::describe_glyph_variants(true);
            }
            Some((value != "1").then(|| value.into()))
        })
        .as_ref()
        .map(|dump| dump.as_deref())
}

/// Append a frame's drawing to the scene dump (`scene_traced`).
pub(crate) fn dump_scene(path: &std::path::Path, digest: u64, drawn: &[String]) {
    use std::io::Write;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path);
    if let Ok(mut file) = file {
        let _ = writeln!(file, "frame {digest:016x}\n{}", drawn.join("\n"));
    }
}
