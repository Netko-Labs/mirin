//! Native renderer for Mirin Metal, drawn by sumi.
//!
//! The React driver in Bun sends trees, patches and window commands to
//! `mirin-metal-host` over stdio. The host parses them and calls [run] or
//! [run_deferred] on its main thread. Input travels back as [NativeUiEvent].
//! The Rust examples use the same renderer directly through channels.

mod access;
mod answer;
mod app_fonts;
mod appearance;
mod caret;
mod check;
mod counters;
mod desktop;
mod dots;
mod drag;
mod drive;
mod edges;
mod edit;
mod embed;
mod events;
mod field;
mod focus;
mod follow;
mod fonts;
mod glass;
#[cfg(target_os = "linux")]
pub mod gpu;
mod grid;
mod height;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod idle;
mod ime;
mod input;
mod layout;
mod list;
mod marks;
mod media;
mod motion;
mod patch;
mod pointer;
mod press;
mod pulse;
mod render;
mod retain;
mod runs;
mod screen;
mod scroll;
mod scrollbar;
mod selection;
mod sim;
mod surface;
mod text_grid;
mod text_mode;
mod titlebar;
#[cfg(target_os = "linux")]
pub mod toplevels;
pub mod trace;
mod tree;
mod value;
mod window;

pub use access::{ACCESSIBLE_MARKER, ACCESS_ROLES_MARKER, APP_NAME_VAR, FIELD_TEXT_MARKER};
pub use caret::blink::CARET_BLINK_MARKER;
pub use check::SETTLE_MARKER;
pub use desktop::{DesktopReply, DesktopRequest};
pub use dots::{DotsProps, DOTS_MARKER};
pub use drive::{run, run_deferred, HostMessage, OPEN_MIN_SIZE_MARKER, RESIDENT_MARKER};
pub use embed::{EmbedProps, EMBED_MARKER};
pub use events::{AccessAction, DisplayChange, EventKind, Modifiers, NativeUiEvent, PointerPhase};
pub use focus::{
    FieldEdit, FocusCommand, FOCUS_COMMANDS_MARKER, FOCUS_EVENTS_MARKER, FOCUS_MARKER,
    GROUP_ENDS_MARKER,
};
pub use fonts::{DISPLAY_FONT_MARKER, FONT_WEIGHTS_MARKER, TABULAR_FIGURES_MARKER};
pub use glass::{Material, GLASS_MARKER};
pub use media::IMAGE_ERROR_MARKER;
pub use motion::MOTION_MARKER;
pub use patch::{parse_patch, PatchOp, PATCH_MARKER, PATCH_PROTOCOL};
pub use pulse::{Pulse, PULSE_MARKER};
pub use render::STATE_LOOKS_MARKER;
pub use scroll::{ScrollCommand, ScrollPosition, SCROLL_MARKER};
pub use sim::{LayoutNode, SimCommand, Step, ACTIVATION_MARKER};
pub use surface::{parse_surface, Surface, EXCLUSIVE_ZONE_MARKER, OPAQUE_SURFACE_MARKER};
pub use text_grid::{GridSpan, TextGridProps, Underline, TEXT_GRID_MARKER};
pub use titlebar::{Chrome, Controls, TitleBar};
pub use tree::{
    parse_tree, Align, Direction, InputProps, InputRun, Justify, Look, NodeId, NodeSpec,
    SelectionRange, TextProps, ViewProps, Weight, Words,
};
pub use value::REBASE_MARKER;
pub use window::{DriverMessage, NativeUiOptions};
