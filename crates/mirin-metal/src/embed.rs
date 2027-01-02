//! Embedded surfaces (`embed`): a box showing what another process draws,
//! such as a browser engine's web page, from GPU buffers on Linux or
//! Core Animation trees, IOSurface textures or compressed frames on macOS.
//! Metal draws the shell around the page and over it, with rounded corners,
//! clipping and opacity.
//!
//! On Linux and macOS the producer listens on a Unix socket (`socket`); the embed connects to
//! it, and again whenever it goes away (`embed/link.rs`). Frames come in with
//! their buffers. The embed tells the producer its size and scale, the keys,
//! pointer and the wheel, and when it is done reading a buffer
//! (`embed/protocol.rs`; the specification is `docs/metal.md`, "Embedded
//! surfaces"). Windows accepts JPEG frames over a private local pipe.
//!
//! Software frames are copied from shared memory on the link thread.
//! A dmabuf is released one paint after a newer one was first painted, so
//! the frame that last sampled it has been submitted. A producer that keeps
//! three buffers never waits on that; with two it waits about a frame.
//! A host that takes `embed` says `"embed":true` in its `protocol` line.

use serde::Deserialize;
use sumi::{div, prelude::*, px, AnyElement, Context};

use crate::window::RootView;

#[cfg(target_os = "linux")]
mod clipboard;
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", target_os = "windows")),
    allow(dead_code)
)]
mod compose;
#[cfg(target_os = "macos")]
mod iosurface;
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", target_os = "windows")),
    allow(dead_code)
)]
mod keys;
#[cfg(target_os = "macos")]
mod layer;
#[cfg(target_os = "linux")]
mod link;
#[cfg(target_os = "macos")]
#[path = "embed/macos.rs"]
mod link;
#[cfg(target_os = "windows")]
#[path = "embed/windows.rs"]
mod link;
#[cfg(target_os = "macos")]
mod place;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod protocol;
#[cfg(target_os = "macos")]
mod scroll;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod surface;

/// In the host binary while it draws `embed` nodes.
pub const EMBED_MARKER: &str = "MIRIN_METAL_EMBED";

/// Props for an `embed` node.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct EmbedProps {
    /// Stable identity: the connection is kept by it across frames.
    pub id: String,
    /// The producer's absolute socket path or authenticated Windows pipe name.
    pub socket: String,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub fill: bool,
    pub corner_radius: f32,
    pub opacity: Option<f32>,
    /// Shortcuts the window hears instead of the producer while the embed
    /// has the keyboard ("ctrl+l", "ctrl+shift+tab"; `keys::passes`).
    pub pass_keys: Vec<String>,
}

/// The embeds of a window, by id, with their connections.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) use surface::Embeds;

/// Elsewhere there is nothing to connect: an embed is an empty box.
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[derive(Default)]
pub(crate) struct Embeds {}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
impl Embeds {
    pub(crate) fn keep(&mut self, _tree: &crate::tree::NodeSpec) {}

    pub(crate) fn focus(&self, _id: &str, _window: &mut sumi::Window, _cx: &mut sumi::App) -> bool {
        false
    }

    pub(crate) fn blur(&self, _id: &str, _window: &sumi::Window) -> bool {
        false
    }

    pub(crate) fn lose_keyboard(&self) {}

    pub(crate) fn holds_focus(
        &self,
        _window: &sumi::Window,
        _tree: &crate::patch::Document,
    ) -> bool {
        false
    }
}

/// The box an embed takes, without its content.
fn sized(props: &EmbedProps) -> sumi::Stateful<sumi::Div> {
    let mut element = div()
        .id(sumi::SharedString::from(props.id.clone()))
        .relative()
        .overflow_hidden();
    if let Some(width) = props.width {
        element = element.w(px(width));
    }
    if let Some(height) = props.height {
        element = element.h(px(height));
    }
    if props.fill {
        element = element.size_full();
    }
    if props.corner_radius > 0.0 {
        element = element.rounded(px(props.corner_radius));
    }
    if let Some(opacity) = props.opacity {
        element = element.opacity(opacity);
    }
    element
}

pub(crate) fn render_embed(
    props: &EmbedProps,
    view: &mut RootView,
    cx: &mut Context<RootView>,
) -> AnyElement {
    if props.id.is_empty() || props.socket.is_empty() {
        return div().into_any_element();
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        surface::render(props, sized(props), view, cx)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (view, cx);
        sized(props).into_any_element()
    }
}
