//! The accessibility tree: what a screen reader (Orca) hears of a Metal
//! window. Built from the element tree and the renderer's own state
//! (`tree.rs`), published over AT-SPI on Linux through AccessKit
//! (`linux.rs`), and through sumi on macOS and Windows (`native.rs`). A screen reader's
//! "press" comes back as a simulated click on that element (`sim.rs`), so it
//! does exactly what the person's click does; its "focus" gives the element
//! the keyboard (`{"kind":"focus"}`) and never presses it.
//!
//! It costs what changed. While the session has accessibility off nothing is
//! built at all, and while it is on but nothing has read the application a
//! window is itself and the element with the keyboard (`stub.rs`). Once
//! something reads it the tree is kept (`published.rs`) and each update makes
//! and hands over only the nodes that differ: the ones a patch reached, the ones laid out differently,
//! the one with the keyboard. What only moved (a scroll, a push from above)
//! is one node: the frame it moved in (`place.rs`).
//!
//! On by default; `MIRIN_METAL_ACCESSIBLE=0` turns it off, and `=all` has
//! it whole before anything reads it. A driver checks
//! the host binary for `ACCESSIBLE_MARKER` before it sends `access` props:
//! a host without them rejects a tree that has them.
//!
//! The application is named by the driver (`MIRIN_METAL_APP_NAME`, the
//! `appName` option), else by its first window's title: what Orca says for
//! the app, never the host binary's file name.

mod act;
mod follow;
mod fragment;
#[cfg(test)]
pub(crate) mod kept_check;
#[cfg(target_os = "linux")]
mod linux;
mod names;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod native;
mod place;
mod published;
mod relations;
mod roles;
#[cfg(not(target_os = "linux"))]
mod silent;
mod stub;
#[cfg(test)]
mod tests;
mod text;
mod tree;
mod walk;
mod window;

pub use roles::ACCESS_ROLES_MARKER;
pub(crate) use window::{Accessibility, Focused};
pub use window::{ACCESSIBLE_MARKER, APP_NAME_VAR, FIELD_TEXT_MARKER};
