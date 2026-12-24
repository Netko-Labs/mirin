//! Files dragged out of a window (`dragFiles`) and dropped on it (`onDrop`).
//!
//! A left press on a view with `dragFiles`, then a move of a few pixels with
//! the button held, offers a copy to the desktop. Files dragged over this
//! window arrive as sumi's external paths. The deepest `onDrop` view under
//! the pointer, inside every scrolling or clipping ancestor, hears `enter`,
//! `over`, `leave`, and `drop`.

use std::path::PathBuf;

use sumi::{Context, ExternalPaths, Pixels, Point, Window};

use crate::desktop::valid_path;
use crate::events::{DropEvent, DropPhase};
use crate::tree::{DragFiles, NodeSpec};
use crate::window::RootView;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(target_os = "windows")]
mod windows;

/// How far the pointer moves with the button held before a press becomes a drag.
const THRESHOLD: f32 = 6.0;
const ICON_SIZE: u32 = 48;

/// The largest icon a drag takes: the platform multiplies the size by the
/// display's scale before it bounds it, and a driver's `3e9` overflows there.
const MAX_ICON_SIZE: u32 = 512;

/// The drag icon's size, in logical pixels: the driver's, within bounds.
fn icon_size(asked: Option<u32>) -> u32 {
    asked.unwrap_or(ICON_SIZE).clamp(1, MAX_ICON_SIZE)
}

fn start_drag(
    window: &Window,
    files: DragFiles,
    ended: sumi::FileDragEnded,
    _cx: &Context<RootView>,
) -> bool {
    if files.paths.is_empty() || !files.paths.iter().all(|path| valid_path(path)) {
        return false;
    }
    let _size = icon_size(files.icon_size);
    #[cfg(target_os = "macos")]
    {
        macos::start(window, &files.paths, _size, ended).is_some()
    }
    #[cfg(target_os = "windows")]
    {
        windows::start(window, files.paths, ended, _cx);
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let paths: Vec<_> = files.paths.iter().map(PathBuf::from).collect();
        let icon = files
            .icon
            .as_deref()
            .filter(|icon| valid_path(icon))
            .map(std::path::Path::new);
        window.start_file_drag(&paths, icon, _size, Some(ended))
    }
}

/// Keep a file selection intact. A path that cannot round-trip through
/// UTF-8 JSON rejects the whole selection, including a final drop.
fn valid_selection(paths: &ExternalPaths) -> bool {
    !paths.paths().is_empty()
        && paths
            .paths()
            .iter()
            .all(|path| path.to_str().is_some_and(valid_path))
}

impl RootView {
    /// A left press on `id`, a view with `dragFiles`.
    pub(crate) fn press_draggable(&mut self, id: &str, at: Point<Pixels>) {
        // Mouse-down bubbles from the innermost draggable view.
        if self.drag_candidate.is_none() {
            self.drag_candidate = Some((id.to_string(), at));
        }
    }

    /// The pointer moved with the left button `held`: start the drag once it is far enough.
    pub(crate) fn drag_moved(
        &mut self,
        at: Point<Pixels>,
        held: bool,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some((id, start)) = &self.drag_candidate else {
            return;
        };
        if !held {
            self.drag_candidate = None;
            return;
        }
        let (dx, dy) = (f32::from(at.x - start.x), f32::from(at.y - start.y));
        if dx.hypot(dy) < THRESHOLD {
            return;
        }
        let id = id.clone();
        self.drag_candidate = None;
        let Some(files) = find_drag_files(&self.tree, &id) else {
            return;
        };
        let events = self.events.clone();
        let source = id.clone();
        let ended: sumi::FileDragEnded = Box::new(move |dropped| events.drag_end(&source, dropped));
        if !start_drag(window, files, ended, cx) {
            self.events.drag_end(&id, false);
        }
    }

    /// The button went up: no drag from this press.
    pub(crate) fn drag_released(&mut self) {
        self.drag_candidate = None;
    }

    /// Files over the window at `at`.
    pub(crate) fn files_over(&mut self, at: Point<Pixels>, paths: &ExternalPaths, window: &Window) {
        if !valid_selection(paths) {
            self.files_gone(window);
            return;
        }
        let target = self.drop_target_at(at);
        if target != self.drop_target {
            if let Some(old) = self.drop_target.take() {
                self.send_drop(&old, DropPhase::Leave, at, &[], window);
            }
            if let Some(new) = &target {
                self.send_drop(new, DropPhase::Enter, at, paths.paths(), window);
            }
            self.drop_target = target;
        } else if let Some(current) = &self.drop_target {
            self.send_drop(current, DropPhase::Over, at, paths.paths(), window);
        }
    }

    /// Files dropped on the window at `at`.
    pub(crate) fn files_dropped(
        &mut self,
        at: Point<Pixels>,
        paths: &ExternalPaths,
        window: &Window,
    ) {
        if !valid_selection(paths) {
            self.files_gone(window);
            return;
        }
        let target = self.drop_target_at(at);
        if let Some(old) = self.drop_target.take() {
            if Some(&old) != target.as_ref() {
                self.send_drop(&old, DropPhase::Leave, at, &[], window);
            }
        }
        if let Some(target) = target {
            self.send_drop(&target, DropPhase::Drop, at, paths.paths(), window);
        }
    }

    /// The drag left the window, or ended elsewhere.
    pub(crate) fn files_gone(&mut self, window: &Window) {
        if let Some(old) = self.drop_target.take() {
            self.send_drop(&old, DropPhase::Leave, Point::default(), &[], window);
        }
    }

    fn send_drop(
        &self,
        id: &str,
        phase: DropPhase,
        at: Point<Pixels>,
        paths: &[PathBuf],
        window: &Window,
    ) {
        let modifiers = window.modifiers();
        self.events.drop_event(
            id,
            DropEvent {
                phase,
                x: f32::from(at.x),
                y: f32::from(at.y),
                paths: paths
                    .iter()
                    .filter_map(|path| path.to_str().map(str::to_string))
                    .collect(),
                ctrl: modifiers.control,
                alt: modifiers.alt,
                shift: modifiers.shift,
            },
        );
    }

    /// The deepest painted `onDrop` view under `at`, inside every scrolling or clipping ancestor.
    fn drop_target_at(&self, at: Point<Pixels>) -> Option<String> {
        let mut found = None;
        self.find_drop_target(&self.tree, at, &mut found);
        found
    }

    fn find_drop_target(&self, node: &NodeSpec, at: Point<Pixels>, found: &mut Option<String>) {
        let NodeSpec::View { props, children } = node else {
            return;
        };
        let bounds = props.id.as_deref().and_then(|id| self.layout.bounds(id));
        let inside = bounds.is_some_and(|bounds| bounds.contains(&at));
        if (props.scroll || props.scroll_x || props.clip) && bounds.is_some() && !inside {
            // Nothing scrolled or clipped out of view takes the drop.
            return;
        }
        if props.on_drop && inside {
            *found = props.id.as_deref().map(str::to_owned);
        }
        for child in children {
            self.find_drop_target(child, at, found);
        }
    }
}

/// The `dragFiles` of the view `id`.
fn find_drag_files(node: &NodeSpec, id: &str) -> Option<DragFiles> {
    let NodeSpec::View { props, children } = node else {
        return None;
    };
    if props.id.as_deref() == Some(id) {
        return props.drag_files.clone();
    }
    children.iter().find_map(|child| find_drag_files(child, id))
}
