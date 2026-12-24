//! Element-tree spec: the JSON envelope a UI driver (the React reconciler in
//! `@mirinjs/metal`) sends to describe what to render. Parsed with serde at
//! the trust boundary; unknown fields are rejected so driver bugs surface
//! instead of silently rendering wrong.

use serde::Deserialize;

mod access;
mod kinds;
pub(crate) mod tagged;

pub use crate::dots::DotsProps;
pub use crate::embed::EmbedProps;
pub use crate::grid::GridTrack;
pub use crate::text_grid::TextGridProps;
pub use access::{AccessProps, AccessValue, Orientation, Tristate};

/// One node in the UI tree. The JSON shape is React-element-like:
/// `{"type":"view","props":{...},"children":[...]}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    deny_unknown_fields,
    remote = "Self"
)]
pub enum NodeSpec {
    View {
        /// Boxed: views carry far more props than the other node types.
        #[serde(default)]
        props: Box<ViewProps>,
        #[serde(default)]
        children: Vec<NodeSpec>,
    },
    Text {
        #[serde(default)]
        props: TextProps,
        /// A text node's children are its string content, concatenated.
        #[serde(default)]
        children: Vec<String>,
    },
    /// A single- or multi-line text field. Editing state (buffer, caret,
    /// selection, focus) lives in the renderer; the driver receives
    /// `change`/`submit`/`selection` events and may reset the contents
    /// through `value` and the selection through `selection`. Boxed: a
    /// field carries more props than the other leaf nodes.
    Input { props: Box<InputProps> },
    /// A vector icon: inline SVG markup drawn as a mask tinted with `color`.
    Svg { props: SvgProps },
    /// A raster image from a local file path.
    Image { props: ImageProps },
    /// A row or field of dots in two colours, drawn in one paint and no
    /// element per dot (`dots.rs`): progress, a history, a picture in dots.
    Dots { props: DotsProps },
    /// Text in fixed cells, drawn in one paint and no element per span
    /// (`text_grid.rs`): a terminal's screen.
    TextGrid { props: TextGridProps },
    /// What another process draws, shown without a copy (`embed.rs`).
    Embed { props: EmbedProps },
}

impl NodeSpec {
    /// A view with nothing in it (what a hidden window is left holding).
    pub(crate) fn empty() -> Self {
        NodeSpec::View {
            props: Box::default(),
            children: Vec::new(),
        }
    }

    /// The id a patch addresses this node by (`patch/`): a view's or an
    /// input's `id`, and the `id` a patching driver gives every other node.
    pub fn key(&self) -> Option<&str> {
        match self {
            NodeSpec::View { props, .. } => props.id.as_deref(),
            NodeSpec::Text { props, .. } => props.id.as_deref(),
            NodeSpec::Input { props } => Some(props.id.as_str()),
            NodeSpec::Svg { props } => props.id.as_deref(),
            NodeSpec::Image { props } => props.id.as_deref(),
            NodeSpec::Dots { props } => props.id.as_deref(),
            NodeSpec::TextGrid { props } => props.id.as_deref(),
            NodeSpec::Embed { props } => Some(props.id.as_str()),
        }
    }
}

/// Props for an `svg` node.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct SvgProps {
    /// Stable identity, only to address the node in a patch (`patch/`).
    pub id: Option<String>,
    /// Complete `<svg>` document. Strokes and fills become the mask; the
    /// renderer paints it with `color`.
    pub markup: String,
    pub size: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub color: Option<String>,
    pub opacity: Option<f32>,
}

/// Props for an `image` node.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ImageProps {
    /// Stable identity, only to address the node in a patch (`patch/`).
    pub id: Option<String>,
    /// Absolute path to a PNG/JPEG/GIF/WebP/SVG file.
    pub src: String,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub fill: bool,
    pub corner_radius: f32,
    /// `cover` crops to fill the box; `contain` (default) letterboxes.
    pub cover: bool,
    pub opacity: Option<f32>,
    /// Emit `imageerror` when the file cannot be drawn: it is not there, or
    /// not an image the host decodes (`media.rs`; needs `id`).
    pub on_error: bool,
}

/// Layout/appearance props for a `view` node (flexbox-flavored, like RN).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewProps {
    /// Stable identity; required for interaction (`onPress`, `hoverBackground`)
    /// and for scrolling, which keeps per-element state.
    pub id: Option<String>,
    pub direction: Direction,
    pub gap: f32,
    pub padding: f32,
    pub padding_x: Option<f32>,
    pub padding_y: Option<f32>,
    pub padding_top: Option<f32>,
    pub padding_bottom: Option<f32>,
    pub padding_left: Option<f32>,
    pub padding_right: Option<f32>,
    /// Margins in px (negative allowed). `*Auto` pushes the node away, like
    /// CSS `margin-left: auto`.
    pub margin_top: Option<f32>,
    pub margin_bottom: Option<f32>,
    pub margin_left: Option<f32>,
    pub margin_right: Option<f32>,
    pub margin_left_auto: bool,
    pub margin_right_auto: bool,
    pub margin_top_auto: bool,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    /// When the view's content height changes, its painted height follows
    /// over this many ms (ease-out cubic), clipping its content meanwhile;
    /// needs `id`, capped at 1000; absent or 0 changes at once (`height.rs`).
    pub height_transition_ms: Option<f32>,
    /// When the view's offsets (`top`, `left`, `right`, `bottom`) or
    /// `opacity` change, it moves to them over this many ms (ease-out cubic)
    /// from where it is drawn; needs `id`, capped at 1000; appearing doesn't
    /// animate (`motion.rs`).
    pub transition_ms: Option<f32>,
    /// Take the node out of flow and place it against its nearest `relative`
    /// ancestor (or the window) using `top`/`left`/`right`/`bottom`.
    pub absolute: bool,
    /// Anchor for absolute descendants.
    pub relative: bool,
    /// Offsets: an absolute node's place against its anchor; any other node
    /// is shifted by them from where the layout put it, its siblings unmoved.
    pub top: Option<f32>,
    pub left: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
    /// Width/height as a fraction (0..1) of the parent.
    pub width_percent: Option<f32>,
    pub height_percent: Option<f32>,
    /// Width / height ratio, e.g. `1.777` for 16:9.
    pub aspect_ratio: Option<f32>,
    /// Wrap children onto new lines along the main axis.
    pub wrap: bool,
    /// `flex > 0` grows into the remaining main-axis space from a zero basis
    /// (CSS `flex: N 1 0%`, React Native `flex: N`), so the content need not
    /// be measured first.
    pub flex: f32,
    /// `grow > 0` grows from the content size (CSS `flex-grow` with
    /// `flex-basis: auto`).
    pub grow: f32,
    /// `false` keeps the node from shrinking below its content; `true` lets
    /// it shrink even inside a scroll view, whose children otherwise keep
    /// their length along it (render.rs).
    pub shrink: Option<bool>,
    /// Fill the parent on both axes (root views typically set this).
    pub fill: bool,
    /// Center children on both axes (shorthand for align + justify center).
    pub center: bool,
    pub align: Option<Align>,
    pub justify: Option<Justify>,
    /// Background color, `#RGB`, `#RRGGBB`, or `#RRGGBBAA`.
    pub background: Option<String>,
    /// Background while hovered (needs `id`).
    pub hover_background: Option<String>,
    /// Background while the pointer is held down on it (GPUI's active
    /// style; needs `id`): drawn by the host, no round trip.
    pub pressed_background: Option<String>,
    /// Border color while hovered, and while pressed (needs `id`).
    pub hover_border_color: Option<String>,
    pub pressed_border_color: Option<String>,
    pub corner_radius: f32,
    /// Border width in px; 0 (default) draws none.
    pub border_width: f32,
    /// Per-side border widths in px; override `borderWidth` for that side.
    pub border_top: Option<f32>,
    pub border_bottom: Option<f32>,
    pub border_left: Option<f32>,
    pub border_right: Option<f32>,
    /// Drop shadow preset: `xs`, `sm`, `md`, `lg`, `xl`.
    pub shadow: Option<String>,
    pub border_color: Option<String>,
    /// Scroll overflowing children vertically (needs `id`).
    pub scroll: bool,
    /// Scroll overflowing children horizontally (needs `id`).
    pub scroll_x: bool,
    /// Clip overflowing children.
    pub clip: bool,
    pub opacity: Option<f32>,
    /// The pointer's shape over this view (needs `id`).
    pub cursor: Option<Cursor>,
    /// The opacity in a loop, a few steps a second, still under Reduce
    /// Motion (`pulse.rs`); multiplies `opacity`.
    pub pulse: Option<crate::pulse::Pulse>,
    /// Glass: the compositor fills the view with this material, rounded at
    /// `cornerRadius`; `background` is painted only where it does not
    /// (`glass.rs`).
    pub material: Option<crate::glass::Material>,
    /// False: the compositor leaves the material's tint (and its contrast
    /// floor) out, and the view's children lay their own (`glass.rs`).
    pub material_tint: Option<bool>,
    /// Emit a `press` event carrying this node's `id` on click/tap.
    pub on_press: bool,
    /// Emit `hover` events (`hovered: true|false`) for this node (needs `id`).
    pub on_hover: bool,
    /// Emit `pointer` events (down on this node, then move/up anywhere until
    /// release) with window coordinates and this node's bounds (needs `id`).
    pub on_pointer: bool,
    /// Emit `contextmenu` on right-click with window coordinates (needs `id`).
    pub on_context_menu: bool,
    /// With `onPress`: letting a button (left or right) go over this view
    /// presses it though the press began elsewhere, once the pointer is
    /// [`crate::press::RELEASE_TRAVEL`] or more from where it went down: a
    /// menu's row chosen by holding the button that opened the menu and
    /// letting go over the row. The innermost such view under the pointer
    /// takes it; a left press that began on it is its own click, as without.
    pub press_on_release: bool,
    /// With `onContextMenu` (an overlay's outside, usually `occlude`): after
    /// its `contextmenu`, the right press goes on to whatever is under it,
    /// embeds included, once this view has left the tree (the app closed
    /// the overlay in its handler); still there after
    /// [`crate::press::PASS_WAIT`], the press is dropped (`press.rs`).
    pub pass_right_press: bool,
    /// Take the keyboard (focused when the node appears and when pressed)
    /// and emit `keydown` for every key, with its modifiers and the text it
    /// types (needs `id`). For views that handle raw keys themselves: a
    /// terminal, a game.
    pub on_key_down: bool,
    /// Emit `wheel` with the scroll delta, in lines (needs `id`).
    pub on_wheel: bool,
    /// Emit `scroll` when this scroll view's offset changes, whoever moved
    /// it (`scroll.rs`; needs `scroll` or `scrollX`).
    pub on_scroll: bool,
    /// At most one `scroll` every this many ms; the offset the view ends on
    /// is told when the wait is over. Absent or 0: one a frame.
    pub scroll_throttle: Option<f32>,
    /// Pressing here and moving drags these files out (`drag.rs`): to any
    /// app's window that takes files, this one's included (needs `id`). The
    /// node hears `dragend` once the drag is over, with whether it was taken.
    pub drag_files: Option<DragFiles>,
    /// With `onPointer`: the pointer's moves over the window while no button
    /// is held come here too, as `hover` phases (a selection's loupe, a
    /// picker's highlight); the first such node in the tree hears them
    /// (`pointer.rs`, needs `id`).
    pub pointer_hover: bool,
    /// Emit `drop` while files are dragged over this node and when they are
    /// dropped on it (needs `id`): the deepest such node under the pointer
    /// gets them.
    pub on_drop: bool,
    /// Stop pointer events from reaching nodes painted underneath (overlays),
    /// the wheel included (render.rs `hitbox_behavior`).
    pub occlude: bool,
    /// A press here moves the window and a double click zooms it, as on a
    /// title bar (needs `id`). Descendants with their own `onPress`,
    /// `onPointer`, or an `input` keep the clicks on them.
    pub drag_region: bool,
    /// Emit a `layout` event with this node's bounds whenever they change
    /// (needs `id`). Popups use it to measure themselves and the window.
    pub on_layout: bool,
    /// Override the parent's cross-axis alignment for this node.
    pub align_self: Option<Align>,
    /// Lay children out as a CSS grid (`grid.rs`) instead of a flex line.
    pub grid: bool,
    /// `grid-template-columns`; without it the grid has one implicit column.
    pub grid_columns: Option<Vec<GridTrack>>,
    /// `grid-template-rows`; rows are implicit (`auto`) otherwise.
    pub grid_rows: Option<Vec<GridTrack>>,
    /// Inline-axis alignment of grid items (CSS `justify-items`).
    pub justify_items: Option<Align>,
    /// This grid item's inline-axis alignment (CSS `justify-self`).
    pub justify_self: Option<Align>,
    /// Grid placement of this node: 1-based lines (negative counts from the
    /// end) and spans, as in CSS `grid-column` / `grid-row`.
    pub col_start: Option<i16>,
    pub col_end: Option<i16>,
    pub col_span: Option<u16>,
    pub row_start: Option<i16>,
    pub row_end: Option<i16>,
    pub row_span: Option<u16>,
    /// Gap between columns / rows, overriding `gap` on that axis.
    pub gap_x: Option<f32>,
    pub gap_y: Option<f32>,
    /// What assistive technology hears for this view (`access/`).
    pub access: Option<AccessProps>,
    /// Takes the keyboard (`focus/`): Tab and Shift+Tab reach it, Space and
    /// Enter press it, and it shows a focus ring once the keyboard moved
    /// focus there (needs `id`). A press with the pointer doesn't focus it.
    pub focusable: bool,
    /// Its focusable descendants are one Tab stop, and the arrow keys move
    /// between them (a segmented control, a radio group, a list).
    pub focus_group: bool,
    /// In a `focusGroup`: moving with the arrows presses the member reached,
    /// as a sidebar's or a tab list's selection follows the keyboard.
    pub selects_on_focus: bool,
    /// While it is in the tree, Tab and Shift+Tab stay inside it (a sheet);
    /// the last trap in document order holds them.
    pub focus_trap: bool,
    /// Draw the focus ring here now, as if the keyboard were on it: a
    /// surface that keeps its own keyboard says where it is (needs `id`).
    /// The ring's color is the nearest `focusRingColor`, as for a stop; it
    /// shows only while the window is active.
    pub focus_ring_shown: bool,
    /// A press inside it leaves the keyboard where it is: the field or the
    /// view that has it keeps it (a combobox's list, whose field keeps
    /// typing), where a press elsewhere gives it back to the window
    /// (`focus/`). Needs `id`.
    pub keeps_focus: bool,
    /// The focus ring's color for this view and the focusable views inside
    /// it (the nearest one set wins).
    pub focus_ring_color: Option<String>,
    /// A band of this color just inside the ring, for this view and the
    /// focusable views inside it (the nearest one set wins): where the ring
    /// crosses something lit in a color it would vanish on (Dashi's accent,
    /// KB-2), the band keeps it seen.
    pub focus_ring_gap_color: Option<String>,
    /// Emit `windowkey` for the keys no focused control takes: while nothing
    /// has the keyboard, or a `focusable` view has it and doesn't use the key
    /// (needs `id`). Never takes the keyboard itself; the last such view in
    /// document order hears them, and one appearing gives the keyboard back
    /// to the window.
    pub on_window_key: bool,
    /// Emit `focus` when it takes the keyboard or lets it go, and when its
    /// ring shows or goes while it has it (`focus/report.rs`; a `focusable`
    /// view's).
    pub on_focus_change: bool,
    /// Emit `accessaction` when a screen reader asks to raise or lower its
    /// value (a slider, a spin button: AT-SPI's `increment` and
    /// `decrement`, `SetCurrentValue`).
    pub on_access_action: bool,
    /// The name another node's accessibility relations call it by
    /// (React Native's `nativeID`; `access/relations.rs`).
    pub native_id: Option<String>,
}

/// The pointer shapes a view can ask for, by their CSS names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cursor {
    ColResize,
    RowResize,
}

/// The files a view drags (`dragFiles`), and the image under the pointer.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DragFiles {
    /// Absolute paths.
    pub paths: Vec<String>,
    /// A PNG, JPEG, or SVG file drawn under the pointer while dragging.
    pub icon: Option<String>,
    /// The icon's size in logical pixels (default 48).
    pub icon_size: Option<u32>,
}

/// Appearance props for a `text` node.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct TextProps {
    /// Stable identity, only to address the node in a patch (`patch/`).
    pub id: Option<String>,
    /// Text color, `#RGB`, `#RRGGBB`, or `#RRGGBBAA`.
    pub color: Option<String>,
    /// Font size in pixels.
    pub size: Option<f32>,
    pub weight: Weight,
    /// Use the system monospace family.
    pub mono: bool,
    /// Use the display cut of the words' family (`Inter Display` for Inter,
    /// where it is installed; the family itself otherwise; `fonts.rs`): for
    /// numbers and titles at 20 px and up. `mono` wins over it.
    pub display: bool,
    /// Figures of one width (OpenType `tnum`, `fonts::tabular_figures`): a
    /// number that changes keeps its place, and numbers in a column line up.
    /// A host that takes it says `"tabularFigures":true`.
    pub tabular: bool,
    /// Keep on one line and end with an ellipsis instead of wrapping.
    pub truncate: bool,
    pub opacity: Option<f32>,
    pub align: Option<TextAlign>,
    pub italic: bool,
    pub underline: bool,
    pub line_through: bool,
    /// Line height in pixels.
    pub line_height: Option<f32>,
    /// How far apart the text's tab stops are, in `0`s of its font; GPUI's
    /// default (4) without it.
    pub tab_size: Option<u32>,
    /// Its color while the nearest view around it with an `id` is hovered
    /// (GPUI's group hover; needs the text's own `id`).
    pub hover_color: Option<String>,
    /// The name another node's accessibility relations call it by.
    pub native_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Props for an `input` node.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InputProps {
    /// Required: keys the editing state and the events.
    pub id: String,
    /// Driver-owned value. When it changes between trees the buffer is reset.
    #[serde(default)]
    pub value: String,
    /// A new number says the app wrote `value` again, even when `value` didn't change: the
    /// driver refused a change it was sent (a key it took for itself) and wants its text back.
    /// With `base_hash` it is a write over that text, and what the field typed into it since
    /// is carried onto the value; without it the buffer is reset to `value`.
    #[serde(default)]
    pub revision: u64,
    /// What the field held, as far as the driver knew, when its app set this
    /// `value`: that text's `events::text_hash`. The hash of `value` itself
    /// says the value is the field's own text coming back; any other says
    /// the app wrote it over that text, and what the field has typed into
    /// that text since is carried onto the value (`field/rebase.rs`).
    /// Without it (a driver from before it) a value the field didn't send
    /// resets the buffer.
    #[serde(default)]
    pub base_hash: Option<u32>,
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Enter inserts a newline; Ctrl/Cmd+Enter submits.
    #[serde(default)]
    pub multiline: bool,
    /// Accept the driver's value and local selections, but no user edits.
    #[serde(default)]
    pub read_only: bool,
    /// Render bullets instead of the text (passwords).
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub mono: bool,
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub placeholder_color: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub padding: f32,
    /// The room before and after the text, in place of `padding` at that side
    /// (a glyph drawn over the field's start).
    #[serde(default)]
    pub padding_left: Option<f32>,
    #[serde(default)]
    pub padding_right: Option<f32>,
    #[serde(default)]
    pub corner_radius: f32,
    #[serde(default)]
    pub border_color: Option<String>,
    #[serde(default)]
    pub focus_border_color: Option<String>,
    #[serde(default)]
    pub width: Option<f32>,
    /// Width as a fraction (0..1) of the parent, e.g. 1 for CSS `width: 100%`.
    #[serde(default)]
    pub width_percent: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub min_height: Option<f32>,
    #[serde(default)]
    pub flex: f32,
    #[serde(default)]
    pub fill: bool,
    /// Focus this input when it first appears.
    #[serde(default)]
    pub autofocus: bool,
    #[serde(default)]
    pub on_change: bool,
    #[serde(default)]
    pub on_submit: bool,
    /// Enter also moves the keyboard on, as Tab does, here in the host:
    /// keys typed right after land in the next field, not this one.
    #[serde(default)]
    pub focus_next_on_submit: bool,
    /// Enter submits a multiline field instead of breaking its line (it
    /// wraps, but holds one paragraph); Ctrl/Cmd+Enter always submits.
    #[serde(default)]
    pub submit_on_enter: bool,
    /// Tab types a tab in a multiline field instead of moving the keyboard
    /// on (a document's text); Shift+Tab and Ctrl/Cmd+Tab still move it.
    #[serde(default)]
    pub insert_tab: bool,
    /// With `insert_tab`: Shift+Tab is reported to the driver (a `key`
    /// event, "Shift+Tab": a list item outdented, `onShiftTab`) instead of
    /// moving the keyboard back.
    #[serde(default)]
    pub shift_tab_key: bool,
    /// How far apart the field's tab stops are, in `0`s of its font; GPUI's
    /// default (4) without it.
    #[serde(default)]
    pub tab_size: Option<u32>,
    /// Report Escape, ArrowUp, and ArrowDown (a launcher's list navigation).
    #[serde(default)]
    pub on_key: bool,
    /// Driver-owned caret and selection (`selection.rs`): when it changes
    /// between trees (or the buffer is reset), the field selects it.
    #[serde(default)]
    pub selection: Option<SelectionRange>,
    /// Report the caret and the selection as they change (`selection` events).
    #[serde(default)]
    pub on_selection: bool,
    /// Report a right press (`contextmenu`, with the offset nearest the
    /// pointer); the caret stays. The innermost `onContextMenu` under the
    /// pointer takes the press, so a view around the field stays quiet.
    #[serde(default)]
    pub on_context_menu: bool,
    /// What is drawn behind selected text; a translucent blue without it.
    #[serde(default)]
    pub selection_color: Option<String>,
    /// The selected words' own colour, over the runs (a theme's white on a
    /// deep selection); the field's colour without it.
    #[serde(default)]
    pub selection_text_color: Option<String>,
    /// Styled runs over the text (`runs.rs`): color, weight, italic, a wash,
    /// underline, strikethrough, a paragraph's size, and runs a press reports.
    #[serde(default)]
    pub runs: Vec<InputRun>,
    /// Ranges washed behind the text whether or not the field is focused
    /// (find's matches), under the selection (`marks.rs`).
    #[serde(default)]
    pub highlights: Vec<Highlight>,
    /// A gutter left of the text with each line's number (`marks.rs`).
    #[serde(default)]
    pub line_numbers: Option<LineNumbers>,
    /// What assistive technology hears for this field (`access/`); boxed, as most fields have none.
    #[serde(default)]
    pub access: Option<Box<AccessProps>>,
    /// A one-line field's text at its right edge (`right`; a calculator's
    /// line), with room for the caret after it. Either way, a line longer
    /// than the field scrolls to keep the caret in view (`follow.rs`).
    #[serde(default)]
    pub align: Option<TextAlign>,
    /// Emit `focus` when it takes the keyboard or lets it go, and when the
    /// keyboard or a press moved it there last (`focus/report.rs`).
    #[serde(default)]
    pub on_focus_change: bool,
    /// The name another node's accessibility relations call it by.
    #[serde(default)]
    pub native_id: Option<String>,
}

/// A styled run over an input's text (`runs.rs`): UTF-16 offsets into its
/// value, `start <= end`, and how that text is drawn. A later run wins where
/// runs overlap. `size` sizes the whole paragraph (or paragraphs) the run is
/// in: GPUI lays a line out at one size. `press`: a press on the run doesn't
/// place the caret; it is reported (`runpress`), as a checkbox in the text is.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct InputRun {
    pub start: usize,
    pub end: usize,
    pub color: Option<String>,
    pub background: Option<String>,
    pub weight: Option<Weight>,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub size: Option<f32>,
    pub press: bool,
    /// The run's family: monospace (`true`, code) or the field's body font
    /// (`false`, in a monospace field); absent, the field's own.
    pub mono: Option<bool>,
}

/// A field's selection: UTF-16 offsets into its text (JavaScript's string
/// indices). `start` is where it began, `end` where the caret is; equal, the
/// caret alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectionRange {
    pub start: usize,
    pub end: usize,
    /// The text the driver's app made this selection in: what the field
    /// held, as far as the driver knew, when the app set it (that text's
    /// `events::text_hash`, as a reported selection carries). A field that
    /// holds another text by the time the tree arrives (it typed meanwhile,
    /// or carried its typing onto the tree's `value`) leaves its caret
    /// where it is (`selection.rs`). Without it (a driver from before it)
    /// only a selection that comes with a value the field rebased is
    /// known to be late.
    #[serde(default)]
    pub text_hash: Option<u32>,
}

/// A range washed behind a field's text: UTF-16 offsets into its text, as
/// a `SelectionRange`'s, the color it is washed in, and its words' own
/// color over the runs (`textColor`: a theme's white on a deep wash), when
/// it has one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Highlight {
    pub start: usize,
    pub end: usize,
    pub color: String,
    #[serde(default)]
    pub text_color: Option<String>,
}

/// A multiline field's line numbers: a gutter `width` px wide (added to the
/// field's left padding), each number drawn in `color` at its line's first
/// drawn row, its right edge `LINE_NUMBER_GAP` px before the text.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineNumbers {
    pub width: f32,
    pub color: String,
}

impl Default for InputProps {
    fn default() -> Self {
        Self {
            id: String::new(),
            value: String::new(),
            revision: 0,
            base_hash: None,
            placeholder: None,
            multiline: false,
            read_only: false,
            secure: false,
            mono: false,
            size: None,
            color: None,
            placeholder_color: None,
            background: None,
            padding: 0.0,
            padding_left: None,
            padding_right: None,
            corner_radius: 0.0,
            border_color: None,
            focus_border_color: None,
            width: None,
            width_percent: None,
            height: None,
            min_height: None,
            flex: 0.0,
            fill: false,
            autofocus: false,
            on_change: false,
            on_submit: false,
            focus_next_on_submit: false,
            submit_on_enter: false,
            insert_tab: false,
            shift_tab_key: false,
            tab_size: None,
            on_key: false,
            selection: None,
            on_selection: false,
            on_context_menu: false,
            selection_color: None,
            selection_text_color: None,
            runs: Vec::new(),
            highlights: Vec::new(),
            line_numbers: None,
            access: None,
            align: None,
            on_focus_change: false,
            native_id: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Column,
    Row,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    /// A row's items line up by their first line of text, whatever its size.
    Baseline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
}

/// A text's weight, CSS's nine (`fonts.rs` draws each; a family without that
/// face draws the nearest it has). Before 2026-11-17 only `normal` to `bold`
/// were taken; a host that takes the rest says `"fontWeights":true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    Thin,
    Extralight,
    Light,
    #[default]
    Normal,
    Medium,
    Semibold,
    Bold,
    Extrabold,
    Black,
}

/// Parse a UI tree from its JSON envelope.
pub fn parse_tree(json: &str) -> Result<NodeSpec, serde_json::Error> {
    serde_json::from_str(json)
}

/// Parse `#RGB`, `#RRGGBB`, or `#RRGGBBAA` into a `0xRRGGBBAA` value. Strict:
/// anything else is rejected (the driver is a trust boundary, not a place for
/// lenient parsing).
pub(crate) fn parse_color(value: &str) -> Option<u32> {
    let hex = value.strip_prefix('#')?;
    // from_str_radix already checks every digit but accepts a leading +.
    if hex.starts_with('+') {
        return None;
    }
    match hex.len() {
        3 => {
            let short = u32::from_str_radix(hex, 16).ok()?;
            let (r, g, b) = ((short >> 8) & 0xf, (short >> 4) & 0xf, short & 0xf);
            Some(((r * 0x11) << 24) | ((g * 0x11) << 16) | ((b * 0x11) << 8) | 0xff)
        }
        6 => u32::from_str_radix(hex, 16)
            .ok()
            .map(|rgb| (rgb << 8) | 0xff),
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

/// Walk the tree and collect every input node, in document order.
pub(crate) fn collect_inputs<'a>(node: &'a NodeSpec, out: &mut Vec<&'a InputProps>) {
    match node {
        NodeSpec::View { children, .. } => {
            for child in children {
                collect_inputs(child, out);
            }
        }
        NodeSpec::Text { .. }
        | NodeSpec::Svg { .. }
        | NodeSpec::Image { .. }
        | NodeSpec::Dots { .. }
        | NodeSpec::TextGrid { .. }
        | NodeSpec::Embed { .. } => {}
        NodeSpec::Input { props } => out.push(props),
    }
}

/// Ids of scrollable views, for pruning renderer-owned scroll state.
pub(crate) fn collect_scroll_ids(node: &NodeSpec, out: &mut std::collections::HashSet<String>) {
    if let NodeSpec::View { props, children } = node {
        if props.scroll || props.scroll_x {
            if let Some(id) = &props.id {
                out.insert(id.clone());
            }
        }
        for child in children {
            collect_scroll_ids(child, out);
        }
    }
}

/// Ids of views that take raw keys (`onKeyDown`), in document order.
pub(crate) fn collect_key_ids(node: &NodeSpec, out: &mut Vec<String>) {
    if let NodeSpec::View { props, children } = node {
        if props.on_key_down {
            if let Some(id) = &props.id {
                out.push(id.clone());
            }
        }
        for child in children {
            collect_key_ids(child, out);
        }
    }
}

#[cfg(test)]
mod tests;
