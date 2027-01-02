//! mirin-metal-host: stdio bridge for the alpha React renderer.
//! The driver process (the React reconciler running in Bun — see
//! `packages/metal`) writes newline-delimited JSON element trees on
//! stdin; interaction events go back as newline-delimited JSON on stdout.
//! This stands in for the eventual in-process FFI wiring.

use std::io::{BufRead, Write};
use std::sync::mpsc;

#[cfg(target_os = "linux")]
use mirin_metal::toplevels::{self, ToplevelCommand, ToplevelUpdate, Toplevels};
use mirin_metal::{
    parse_patch, parse_surface, parse_tree, run, run_deferred, DriverMessage, EventKind, FieldEdit,
    FocusCommand, HostMessage, NativeUiEvent, NativeUiOptions, ScrollCommand, SimCommand, Surface,
    TitleBar, ACCESS_ROLES_MARKER, ACTIVATION_MARKER, CARET_BLINK_MARKER, DISPLAY_FONT_MARKER,
    DOTS_MARKER, EMBED_MARKER, EXCLUSIVE_ZONE_MARKER, FIELD_TEXT_MARKER, FOCUS_COMMANDS_MARKER,
    FOCUS_EVENTS_MARKER, FONT_WEIGHTS_MARKER, GLASS_MARKER, GROUP_ENDS_MARKER, IMAGE_ERROR_MARKER,
    MOTION_MARKER, OPAQUE_SURFACE_MARKER, OPEN_MIN_SIZE_MARKER, PATCH_MARKER, PATCH_PROTOCOL,
    PULSE_MARKER, REBASE_MARKER, RESIDENT_MARKER, SCROLL_MARKER, SETTLE_MARKER, STATE_LOOKS_MARKER,
    TABULAR_FIGURES_MARKER, TEXT_GRID_MARKER,
};

/// Privileged APIs a driver can ask for (`MIRIN_METAL_CAPABILITIES`, comma
/// separated; the `capabilities` key in docs/api-design.md §1a).
const CAPABILITIES: &[&str] = &["shell.toplevels"];

/// What a stdin line asks for: the window (a tree or a simulation), or a
/// taskbar action on another window (`{"toplevel": {...}}`, needs the
/// `shell.toplevels` capability).
enum HostLine {
    Window(DriverMessage),
    /// A deferred host's window (`MIRIN_METAL_DEFERRED=1`): at last, or again
    /// after a hide.
    Open(NativeUiOptions),
    /// `{"hide":true}`: a deferred host's window goes, the host stays.
    Hide,
    #[cfg(target_os = "linux")]
    Toplevel(ToplevelCommand),
}

/// Where the reader thread sends what the lines ask of the window: a host
/// with its window from the start, or a deferred one that opens, hides, and
/// opens it again.
enum WindowSink {
    Shown(mpsc::Sender<DriverMessage>),
    Deferred(mpsc::Sender<HostMessage>),
}

impl WindowSink {
    /// Pass a line on; false once the window side has gone.
    fn send(&self, line: HostLine) -> bool {
        match (self, line) {
            (WindowSink::Shown(tx), HostLine::Window(message)) => tx.send(message).is_ok(),
            (WindowSink::Shown(_), HostLine::Open(_)) => {
                eprintln!("[mirin-metal-host] rejected line: the window is already open");
                true
            }
            (WindowSink::Shown(_), HostLine::Hide) => {
                eprintln!(
                    "[mirin-metal-host] rejected line: hide needs a deferred host ({RESIDENT_MARKER}, MIRIN_METAL_DEFERRED=1)"
                );
                true
            }
            (WindowSink::Deferred(tx), HostLine::Window(message)) => {
                tx.send(HostMessage::Driver(message)).is_ok()
            }
            (WindowSink::Deferred(tx), HostLine::Open(options)) => {
                tx.send(HostMessage::Open(Box::new(options))).is_ok()
            }
            (WindowSink::Deferred(tx), HostLine::Hide) => tx.send(HostMessage::Hide).is_ok(),
            #[cfg(target_os = "linux")]
            (_, HostLine::Toplevel(_)) => true,
        }
    }
}

/// `{"open": {...}}`: what `MIRIN_METAL_TITLE`, `_APP_ID`, `_SIZE`,
/// `_MIN_SIZE` (`minWidth` and `minHeight`), `_SURFACE`, and `_TITLEBAR` say
/// for a host started without a window.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenRequest {
    title: Option<String>,
    app_id: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
    min_width: Option<f32>,
    min_height: Option<f32>,
    surface: Option<serde_json::Value>,
    title_bar: Option<String>,
}

/// A deferred window's least size: both sizes, at least 1 and finite, or
/// neither (as `MIRIN_METAL_MIN_SIZE`).
fn open_min_size(width: Option<f32>, height: Option<f32>) -> Result<Option<(f32, f32)>, String> {
    match (width, height) {
        (None, None) => Ok(None),
        (Some(w), Some(h)) if w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0 => {
            Ok(Some((w, h)))
        }
        _ => Err(format!(
            "open ({OPEN_MIN_SIZE_MARKER}): minWidth and minHeight go together, each at least 1"
        )),
    }
}

/// A window size a line asks for (`size`, `minSize`), in logical px.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SizeRequest {
    width: f32,
    height: f32,
}

fn parse_host_line(line: &str) -> Result<HostLine, String> {
    if line.trim_start().starts_with("{\"desktop\"") {
        return mirin_metal::DesktopRequest::parse(line)
            .map(DriverMessage::Desktop)
            .map(HostLine::Window);
    }
    if line.trim_start().starts_with("{\"open\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct OpenLine {
            open: OpenRequest,
        }
        let parsed: OpenLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let open = parsed.open;
        let size = open.width.zip(open.height);
        let min_size = open_min_size(open.min_width, open.min_height)?;
        let surface = open.surface.map(|surface| surface.to_string());
        return window_options(
            open.title.unwrap_or_else(|| "mirin metal".into()),
            open.app_id,
            size,
            surface.as_deref(),
            open.title_bar.as_deref(),
        )
        .map(|options| {
            HostLine::Open(NativeUiOptions {
                min_size,
                ..options
            })
        });
    }
    // A resident host's window goes; the host, its GPU context, and the tree stay.
    if line.trim_start().starts_with("{\"hide\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct HideLine {
            hide: bool,
        }
        let parsed: HideLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if !parsed.hide {
            return Err("\"hide\" must be true".into());
        }
        return Ok(HostLine::Hide);
    }
    // A lock surface's way out, after the driver authenticated the person.
    if line.trim_start().starts_with("{\"unlock\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct UnlockLine {
            unlock: bool,
        }
        let parsed: UnlockLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if !parsed.unlock {
            return Err("\"unlock\" must be true".into());
        }
        return Ok(HostLine::Window(DriverMessage::Unlock));
    }
    // Reduce Motion turned on or off: pulsing views stand still (`pulse.rs`).
    if line.trim_start().starts_with("{\"reduceMotion\"") {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct ReduceMotionLine {
            reduce_motion: bool,
        }
        let parsed: ReduceMotionLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        return Ok(HostLine::Window(DriverMessage::ReduceMotion(
            parsed.reduce_motion,
        )));
    }
    // The caret's blink turned on or off: off, carets are steady (`caret/blink.rs`).
    if line.trim_start().starts_with("{\"caretBlink\"") {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct CaretBlinkLine {
            caret_blink: bool,
        }
        let parsed: CaretBlinkLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        return Ok(HostLine::Window(DriverMessage::CaretBlink(
            parsed.caret_blink,
        )));
    }
    // The app hides its window's controls, or shows them again (a sidebar
    // with the controls in its top row hidden or shown).
    if line.trim_start().starts_with("{\"windowControls\"") {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct ControlsLine {
            window_controls: bool,
        }
        let parsed: ControlsLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        return Ok(HostLine::Window(DriverMessage::WindowControls(
            parsed.window_controls,
        )));
    }
    // The app places its window's controls (a sidebar on the right, or
    // floating in), or puts them back where the platform does (`null`).
    if line.trim_start().starts_with("{\"windowControlsOrigin\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Origin {
            x: f32,
            y: f32,
        }
        // An object only (serde would take `[x, y]` for the struct too).
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct OriginLine {
            window_controls_origin: Option<serde_json::Map<String, serde_json::Value>>,
        }
        let parsed: OriginLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let origin = match parsed.window_controls_origin {
            None => None,
            Some(map) => {
                let at: Origin = serde_json::from_value(serde_json::Value::Object(map))
                    .map_err(|e| e.to_string())?;
                Some((at.x, at.y))
            }
        };
        if origin.is_some_and(|(x, y)| !x.is_finite() || !y.is_finite()) {
            return Err("\"windowControlsOrigin\" must be finite".into());
        }
        return Ok(HostLine::Window(DriverMessage::WindowControlsOrigin(
            origin,
        )));
    }
    if line.trim_start().starts_with("{\"title\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct TitleLine {
            title: String,
        }
        let parsed: TitleLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        return Ok(HostLine::Window(DriverMessage::Title(parsed.title)));
    }
    // The app resizes its own window (a sidebar shown or hidden).
    if line.trim_start().starts_with("{\"size\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct SizeLine {
            size: SizeRequest,
        }
        let parsed: SizeLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let SizeRequest { width, height } = parsed.size;
        if !(width.is_finite() && height.is_finite() && width >= 1.0 && height >= 1.0) {
            return Err("\"size\" needs a width and a height of at least 1".into());
        }
        return Ok(HostLine::Window(DriverMessage::Size(width, height)));
    }
    // The app's least size changes (a sidebar shown or hidden).
    if line.trim_start().starts_with("{\"minSize\"") {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct MinSizeLine {
            min_size: SizeRequest,
        }
        let parsed: MinSizeLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let SizeRequest { width, height } = parsed.min_size;
        if !(width.is_finite() && height.is_finite() && width >= 1.0 && height >= 1.0) {
            return Err("\"minSize\" needs a width and a height of at least 1".into());
        }
        return Ok(HostLine::Window(DriverMessage::MinSize(width, height)));
    }
    // A panel's exclusive zone moves with its new height (a bar whose words grew).
    if line.trim_start().starts_with("{\"exclusiveZone\"") {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct ExclusiveZoneLine {
            exclusive_zone: i32,
        }
        let parsed: ExclusiveZoneLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if parsed.exclusive_zone < -1 {
            return Err(format!(
                "\"exclusiveZone\" must be -1 or more, got {}",
                parsed.exclusive_zone
            ));
        }
        return Ok(HostLine::Window(DriverMessage::ExclusiveZone(
            parsed.exclusive_zone,
        )));
    }
    // The app scrolls a view to an offset; an axis it leaves out stays.
    if line.trim_start().starts_with("{\"scrollTo\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            id: String,
            x: Option<f32>,
            y: Option<f32>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct ScrollToLine {
            scroll_to: Request,
        }
        let parsed: ScrollToLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let Request { id, x, y } = parsed.scroll_to;
        if x.is_none() && y.is_none() || [x, y].iter().flatten().any(|at| !at.is_finite()) {
            return Err("\"scrollTo\" needs an x or a y, each a number".into());
        }
        return Ok(HostLine::Window(DriverMessage::Scroll(ScrollCommand::To {
            id,
            x,
            y,
        })));
    }
    // The app shows a node: the views around it scroll the least that does.
    if line.trim_start().starts_with("{\"scrollIntoView\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            id: String,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct ScrollIntoViewLine {
            scroll_into_view: Request,
        }
        let parsed: ScrollIntoViewLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let id = parsed.scroll_into_view.id;
        return Ok(HostLine::Window(DriverMessage::Scroll(
            ScrollCommand::IntoView { id },
        )));
    }
    // The app moves the keyboard (`ViewHandle.focus()`, `focus/driver.rs`).
    if line.trim_start().starts_with("{\"focus\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            id: String,
            visible: Option<bool>,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct FocusLine {
            focus: Request,
        }
        let parsed: FocusLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let Request { id, visible } = parsed.focus;
        return Ok(HostLine::Window(DriverMessage::Focus(
            FocusCommand::Focus { id, visible },
        )));
    }
    // The app gives the keyboard back to the window (`ViewHandle.blur()`).
    if line.trim_start().starts_with("{\"blur\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            id: String,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct BlurLine {
            blur: Request,
        }
        let parsed: BlurLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        return Ok(HostLine::Window(DriverMessage::Focus(FocusCommand::Blur {
            id: parsed.blur.id,
        })));
    }
    // A field's editing menu: cut, copy, paste or select all there (`TextInputHandle.edit()`).
    if line.trim_start().starts_with("{\"edit\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            id: String,
            command: FieldEdit,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct EditLine {
            edit: Request,
        }
        let parsed: EditLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let Request { id, command } = parsed.edit;
        return Ok(HostLine::Window(DriverMessage::Focus(FocusCommand::Edit {
            id,
            command,
        })));
    }
    #[cfg(target_os = "linux")]
    if line.trim_start().starts_with("{\"toplevel\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct ToplevelLine {
            toplevel: ToplevelCommand,
        }
        let parsed: ToplevelLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        return Ok(HostLine::Toplevel(parsed.toplevel));
    }
    parse_line(line).map(HostLine::Window)
}

/// One interaction event as the line the driver reads.
fn event_line(event: &NativeUiEvent) -> serde_json::Value {
    if let EventKind::DisplayChange { kind, id } = &event.kind {
        return serde_json::json!({"type":event.kind.name(),"kind":kind,"id":id});
    }
    if matches!(event.kind, EventKind::SystemSleep | EventKind::SystemWake) {
        return serde_json::json!({"type":event.kind.name()});
    }
    if let EventKind::ApplicationMenu { revision, id } = &event.kind {
        return serde_json::json!({"type":event.kind.name(), "revision":revision, "id":id});
    }
    if let EventKind::Notification { id } = &event.kind {
        return serde_json::json!({"type":event.kind.name(), "id":id});
    }
    if let EventKind::GlobalShortcut { id } = &event.kind {
        return serde_json::json!({"type":event.kind.name(), "id":id});
    }
    if let EventKind::TrayQuit = &event.kind {
        return serde_json::json!({"type":event.kind.name(), "action":"quit"});
    }
    if let EventKind::Tray = &event.kind {
        return serde_json::json!({"type":event.kind.name(), "action":"activate"});
    }
    if let EventKind::Desktop(reply) = &event.kind {
        let mut line = serde_json::json!(reply);
        line["type"] = serde_json::json!(event.kind.name());
        return line;
    }
    let mut line = serde_json::json!({ "type": event.kind.name(), "nodeId": event.node_id });
    if let Some(value) = event.kind.value() {
        line["value"] = serde_json::Value::String(value.to_string());
    }
    if let EventKind::Selection {
        start,
        end,
        text_hash,
    } = &event.kind
    {
        line["start"] = serde_json::json!(start);
        line["end"] = serde_json::json!(end);
        line["textHash"] = serde_json::json!(text_hash);
    }
    if let EventKind::Change {
        base_hash,
        text_hash,
        ..
    } = &event.kind
    {
        if let Some(base_hash) = base_hash {
            line["baseHash"] = serde_json::json!(base_hash);
        }
        line["textHash"] = serde_json::json!(text_hash);
    }
    if let EventKind::Hover { hovered } = &event.kind {
        line["hovered"] = serde_json::Value::Bool(*hovered);
    }
    if let EventKind::Pointer {
        phase,
        x,
        y,
        modifiers,
        ..
    } = &event.kind
    {
        line["phase"] = serde_json::json!(phase.name());
        line["x"] = serde_json::json!(x);
        line["y"] = serde_json::json!(y);
        write_modifiers(&mut line, modifiers);
    }
    if let Some(bounds) = &event.bounds {
        line["bounds"] = serde_json::json!({
            "x": bounds.x, "y": bounds.y,
            "width": bounds.width, "height": bounds.height,
        });
    }
    if let EventKind::ContextMenu {
        x,
        y,
        modifiers,
        offset,
    } = &event.kind
    {
        line["x"] = serde_json::json!(x);
        line["y"] = serde_json::json!(y);
        if let Some(offset) = offset {
            line["offset"] = serde_json::json!(offset);
        }
        write_modifiers(&mut line, modifiers);
    }
    if let EventKind::Press(modifiers) = &event.kind {
        write_modifiers(&mut line, modifiers);
    }
    if let EventKind::RunPress {
        run,
        offset,
        modifiers,
    } = &event.kind
    {
        line["run"] = serde_json::json!(run);
        line["offset"] = serde_json::json!(offset);
        write_modifiers(&mut line, modifiers);
    }
    if let EventKind::KeyDown(key) | EventKind::WindowKey { key, .. } = &event.kind {
        line["key"] = serde_json::json!(key.key);
        if let Some(text) = &key.text {
            line["text"] = serde_json::json!(text);
        }
        line["ctrl"] = serde_json::json!(key.ctrl);
        line["alt"] = serde_json::json!(key.alt);
        line["shift"] = serde_json::json!(key.shift);
        line["meta"] = serde_json::json!(key.platform);
        line["repeat"] = serde_json::json!(key.repeat);
    }
    if let EventKind::WindowKey {
        pasted: Some(pasted),
        ..
    } = &event.kind
    {
        line["pasted"] = serde_json::json!(pasted);
    }
    if let EventKind::Visibility { visible } = &event.kind {
        line["visible"] = serde_json::json!(visible);
    }
    if let EventKind::Typing { typing } = &event.kind {
        line["typing"] = serde_json::json!(typing);
    }
    if let EventKind::Focus { focused, visible } = &event.kind {
        line["focused"] = serde_json::json!(focused);
        line["visible"] = serde_json::json!(visible);
    }
    if let EventKind::Drop(drop) = &event.kind {
        line["phase"] = serde_json::json!(drop.phase.name());
        line["x"] = serde_json::json!(drop.x);
        line["y"] = serde_json::json!(drop.y);
        line["paths"] = serde_json::json!(drop.paths);
        line["ctrl"] = serde_json::json!(drop.ctrl);
        line["alt"] = serde_json::json!(drop.alt);
        line["shift"] = serde_json::json!(drop.shift);
    }
    if let EventKind::DragEnd { dropped } = &event.kind {
        line["dropped"] = serde_json::json!(dropped);
    }
    if let EventKind::Wheel { dx, dy } = &event.kind {
        line["dx"] = serde_json::json!(dx);
        line["dy"] = serde_json::json!(dy);
    }
    if let EventKind::Scroll(position) = &event.kind {
        line["x"] = serde_json::json!(position.x);
        line["y"] = serde_json::json!(position.y);
        line["contentWidth"] = serde_json::json!(position.content_width);
        line["contentHeight"] = serde_json::json!(position.content_height);
        line["width"] = serde_json::json!(position.width);
        line["height"] = serde_json::json!(position.height);
    }
    if let EventKind::Chrome(chrome) = &event.kind {
        line["titleBar"] = serde_json::json!(chrome.title_bar.name());
        line["controls"] = match &chrome.controls {
            Some(c) => serde_json::json!({
                "x": c.x, "y": c.y, "width": c.width, "height": c.height,
            }),
            None => serde_json::Value::Null,
        };
        if chrome.movable {
            line["movable"] = serde_json::json!(true);
        }
    }
    if let EventKind::Active { active } = &event.kind {
        line["active"] = serde_json::json!(active);
    }
    if let EventKind::Scale { scale } = &event.kind {
        line["scale"] = serde_json::json!(scale);
    }
    if let EventKind::Appearance { dark } = &event.kind {
        line["appearance"] = serde_json::json!(if *dark { "dark" } else { "light" });
    }
    if let EventKind::Glass {
        drawing,
        tone,
        untinted,
    } = &event.kind
    {
        line["drawing"] = serde_json::json!(drawing);
        line["tone"] = serde_json::json!(tone);
        line["untinted"] = serde_json::json!(untinted);
    }
    if let EventKind::Settled {
        quiet,
        scene,
        frames,
    } = &event.kind
    {
        line["quiet"] = serde_json::json!(quiet);
        if let Some(scene) = scene {
            line["scene"] = serde_json::json!(scene);
        }
        if let Some(frames) = frames {
            line["frames"] = serde_json::json!(frames);
        }
    }
    if let EventKind::Layout { nodes } = &event.kind {
        line["nodes"] = serde_json::Value::Array(
            nodes
                .iter()
                .map(|node| {
                    serde_json::json!({
                        "id": node.id, "x": node.x, "y": node.y,
                        "width": node.width, "height": node.height,
                    })
                })
                .collect(),
        );
    }
    line
}

/// The modifiers held during a press, a right-click or a pointer phase, named as `keydown` names them.
fn write_modifiers(line: &mut serde_json::Value, modifiers: &mirin_metal::Modifiers) {
    line["shift"] = serde_json::json!(modifiers.shift);
    line["ctrl"] = serde_json::json!(modifiers.ctrl);
    line["alt"] = serde_json::json!(modifiers.alt);
    line["meta"] = serde_json::json!(modifiers.platform);
}

/// Write one JSON line to stdout. Holding the lock for the whole line keeps
/// the event and toplevel threads from interleaving.
fn write_line(line: &serde_json::Value) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
}

fn requested_capabilities() -> Vec<String> {
    let Ok(list) = std::env::var("MIRIN_METAL_CAPABILITIES") else {
        return Vec::new();
    };
    let requested: Vec<String> = list
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect();
    if let Some(unknown) = requested
        .iter()
        .find(|name| !CAPABILITIES.contains(&name.as_str()))
    {
        eprintln!("[mirin-metal-host] MIRIN_METAL_CAPABILITIES: unknown capability \"{unknown}\"");
        std::process::exit(2);
    }
    requested
}

/// Start the `shell.toplevels` watcher; its updates go to stdout as
/// `{"type":"toplevel",...}` and `{"type":"toplevel-closed","id":N}`.
#[cfg(target_os = "linux")]
fn start_toplevels() -> Option<Toplevels> {
    let watched = toplevels::watch(|update| {
        let line = match update {
            ToplevelUpdate::Changed(toplevel) => {
                serde_json::json!({ "type": "toplevel", "toplevel": toplevel })
            }
            ToplevelUpdate::Closed(id) => {
                serde_json::json!({ "type": "toplevel-closed", "id": id })
            }
        };
        write_line(&line);
    });
    match watched {
        Ok(toplevels) => Some(toplevels),
        Err(error) => {
            eprintln!("[mirin-metal-host] shell.toplevels unavailable: {error}");
            None
        }
    }
}

/// A stdin line is a tree, a patch (`{"patch": [...]}`), or `{"sim": {...}}`.
fn parse_line(line: &str) -> Result<DriverMessage, String> {
    if line.trim_start().starts_with("{\"patch\"") {
        return parse_patch(line)
            .map(DriverMessage::Patch)
            .map_err(|e| e.to_string());
    }
    // Parse once: trees are large, and sim lines are recognisable by their
    // leading key (the driver writes `{"sim":…}` for them).
    if line.trim_start().starts_with("{\"sim\"") {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct SimLine {
            sim: SimCommand,
        }
        let parsed: SimLine = serde_json::from_str(line).map_err(|e| e.to_string())?;
        return Ok(DriverMessage::Sim(parsed.sim));
    }
    parse_tree(line)
        .map(|tree| DriverMessage::Tree(Box::new(tree)))
        .map_err(|e| e.to_string())
}

/// `MIRIN_METAL_PROFILE=<path>` (with `--features profiling`): sample the
/// process for `MIRIN_METAL_PROFILE_SECS` seconds (default 10) and write
/// folded stacks (`frame;frame;frame count`) to `<path>`.
/// `MIRIN_METAL_PROFILE_AFTER` seconds pass first (default 0), to leave the
/// first frames out.
#[cfg(feature = "profiling")]
fn start_profiler() {
    let Ok(path) = std::env::var("MIRIN_METAL_PROFILE") else {
        return;
    };
    let seconds = std::env::var("MIRIN_METAL_PROFILE_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(10);
    let after = std::env::var("MIRIN_METAL_PROFILE_AFTER")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(after));
        let guard = match pprof::ProfilerGuardBuilder::default()
            .frequency(1000)
            .build()
        {
            Ok(guard) => guard,
            Err(error) => {
                eprintln!("[mirin-metal-host] profiler failed to start: {error}");
                return;
            }
        };
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        let report = match guard.report().build() {
            Ok(report) => report,
            Err(error) => {
                eprintln!("[mirin-metal-host] profiler report failed: {error}");
                return;
            }
        };
        let mut folded = String::new();
        for (frames, count) in &report.data {
            let stack: Vec<String> = frames
                .frames
                .iter()
                .rev()
                .flat_map(|symbols| symbols.iter().rev().map(|symbol| symbol.name()))
                .collect();
            folded.push_str(&format!(
                "{};{} {count}\n",
                frames.thread_name,
                stack.join(";")
            ));
        }
        match std::fs::write(&path, folded) {
            Ok(()) => eprintln!("[mirin-metal-host] profile written to {path}"),
            Err(error) => eprintln!("[mirin-metal-host] profile write failed: {error}"),
        }
    });
}

#[cfg(not(feature = "profiling"))]
fn start_profiler() {}

fn main() {
    // Traced opens are timed from here (`first content frame painted`).
    mirin_metal::trace::mark_start();
    // Asked by gpu::prefer_display_gpu, in a child of the host: answer and exit.
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some(mirin_metal::gpu::PROBE_ARG) {
        mirin_metal::gpu::answer_probe();
    }
    // Before any thread or GPUI starts: Vulkan reads this at load.
    #[cfg(target_os = "linux")]
    if let Some(filter) = mirin_metal::gpu::prefer_display_gpu() {
        mirin_metal::trace::log(format_args!("vulkan drivers limited to {filter}"));
    }
    start_profiler();
    // Before anything else on stdout: this host applies patches, so the
    // driver may send them after its next whole tree (`patch/`).
    mirin_metal::trace::log(format_args!(
        "{PATCH_MARKER}: patch protocol {PATCH_PROTOCOL}"
    ));
    mirin_metal::trace::log(format_args!("{SETTLE_MARKER}: the settle simulation"));
    mirin_metal::trace::log(format_args!(
        "{ACTIVATION_MARKER}: a window made active or not by simulation"
    ));
    mirin_metal::trace::log(format_args!(
        "{REBASE_MARKER}: a field's edit is carried onto a value written meanwhile"
    ));
    mirin_metal::trace::log(format_args!(
        "{SCROLL_MARKER}: a scroll view's offset, read and written"
    ));
    mirin_metal::trace::log(format_args!(
        "{IMAGE_ERROR_MARKER}: an image that cannot be drawn tells the driver"
    ));
    mirin_metal::trace::log(format_args!(
        "{OPAQUE_SURFACE_MARKER}: a surface opened opaque when the driver says it is"
    ));
    mirin_metal::trace::log(format_args!(
        "{EXCLUSIVE_ZONE_MARKER}: a layer surface's exclusive zone moved while it is open"
    ));
    mirin_metal::trace::log(format_args!(
        "{FIELD_TEXT_MARKER}: a field's text over AT-SPI, and the settext and inserttext simulations"
    ));
    mirin_metal::trace::log(format_args!(
        "{FONT_WEIGHTS_MARKER}: texts in all nine weights; {DISPLAY_FONT_MARKER}: a text's display cut"
    ));
    mirin_metal::trace::log(format_args!(
        "{TABULAR_FIGURES_MARKER}: a text's figures of one width"
    ));
    mirin_metal::trace::log(format_args!(
        "{DOTS_MARKER}: a row or field of dots in one paint"
    ));
    mirin_metal::trace::log(format_args!(
        "{TEXT_GRID_MARKER}: text in fixed cells in one paint"
    ));
    mirin_metal::trace::log(format_args!(
        "{EMBED_MARKER}: what another process draws, shown inside the window"
    ));
    mirin_metal::trace::log(format_args!(
        "{PULSE_MARKER}: a view's opacity in a loop, still under reduceMotion"
    ));
    mirin_metal::trace::log(format_args!(
        "{MOTION_MARKER}: a view's offsets and opacity eased to new ones (transitionMs)"
    ));
    mirin_metal::trace::log(format_args!(
        "{CARET_BLINK_MARKER}: a field's caret fades on a cycle, steady while typing, still at rest"
    ));
    mirin_metal::trace::log(format_args!(
        "{GLASS_MARKER}: a view's material, glass the compositor draws with its frame"
    ));
    mirin_metal::trace::log(format_args!(
        "{FOCUS_COMMANDS_MARKER}: the focus and blur lines; {FOCUS_EVENTS_MARKER}: focus events; \
         {GROUP_ENDS_MARKER}: Home and End in a focus group"
    ));
    mirin_metal::trace::log(format_args!(
        "{ACCESS_ROLES_MARKER}: roles, states, values, relations and actions for screen readers; \
         {STATE_LOOKS_MARKER}: pressed and hovered looks the host draws"
    ));
    let mut protocol = serde_json::json!({
        "type": "protocol",
        "nodeId": "root",
        "hostVersion": env!("CARGO_PKG_VERSION"),
        "patches": PATCH_PROTOCOL,
        // This host takes the `settle` simulation and answers `settled`.
        "settle": true,
        // And the `activate` and `deactivate` window simulations.
        "activation": true,
        // This host takes a field's `baseHash` and carries what was typed
        // onto a value written meanwhile (`field/rebase.rs`).
        "rebase": true,
        // And a `selection`'s `textHash`: one made in a text the field no
        // longer holds is dropped (`selection.rs`).
        "selectionHash": true,
        // And does not report back a selection the driver's tree set
        // (`SelectionState::took`).
        "noSelectionEcho": true,
        // And a new `revision` with a `baseHash` as a write: the keys typed
        // after a refused one are carried onto the value (`value.rs`).
        "revisionRebase": true,
        // This host reports a scroll view's offset (`onScroll`) and takes
        // `scrollTo` and `scrollIntoView` lines (`scroll.rs`).
        "scroll": true,
        // This host tells the driver of an image it cannot draw (`onError`).
        "imageError": true,
        // This host opens a surface that says `"opaque":true` opaque
        // (`surface.rs`); one from before refuses that surface.
        "opaqueSurface": true,
        // This host takes the `exclusiveZone` line: a layer surface's zone
        // moves while it is open (`surface.rs`); one from before refuses it.
        "exclusiveZone": true,
        // This host publishes a field's text to screen readers and agents
        // (AT-SPI `Text`, `EditableText`) and takes the `settext` and
        // `inserttext` simulations (`edit.rs`).
        "fieldText": true,
        // A driver can send a selectable, read-only input instead of static text.
        "readOnly": true,
        // This host draws a run's `mono` (a run's own family) and takes a
        // field's `shiftTabKey` (Shift+Tab to the driver, `onShiftTab`); one
        // from before refuses a tree with either.
        "runFont": true,
        "shiftTabKey": true,
        // This host draws all nine weights, thin to black (`fonts.rs`), and
        // a text's `display` cut; one from before refuses a tree with either.
        "fontWeights": true,
        "displayFont": true,
        // This host draws `dots` nodes in one paint (`dots.rs`).
        "dots": true,
        // This host shows `embed` nodes: another process's frames on
        // Linux and macOS (`embed.rs`).
        "embed": true,
        // An embed takes `passKeys` (shortcuts the window hears instead of
        // the producer) and shows the producer's `cursor`; one from before
        // refuses a tree with `passKeys`.
        "embedKeys": true,
        // The driver's `focus` and `blur` lines reach an embed too
        // (`EmbedHandle`, `focus/driver.rs`).
        "embedFocus": true,
        // This host loops a view's opacity (`pulse`) a few steps a second and
        // takes the `reduceMotion` line (`pulse.rs`).
        "pulse": true,
        // This host blinks a field's caret (Phase) and takes the
        // `caretBlink` line (`caret/blink.rs`).
        "caretBlink": true,
        // This host eases a view's offsets and opacity (`transitionMs`,
        // `motion.rs`); one from before refuses a tree with it.
        "motion": true,
        // This host takes a view's `material` (glass, `glass.rs`); one from
        // before refuses a tree with it.
        "glass": true,
        // This host takes a view's `materialTint` (false: the compositor
        // leaves the tint out where it can, the `glass` event's `untinted`);
        // one from before refuses a tree with it.
        "materialTint": true,
        // This host takes a view's `keepsFocus` (a press inside it leaves the
        // keyboard where it is), and a press anywhere else gives a focused
        // field's keyboard back to the window; one from before refuses it.
        "keepsFocus": true,
        // This host draws a ring's `focusRingGapColor` and reports the
        // window's glass (`glass`: drawn or not, and the backdrop's tone).
        "focusGap": true,
        // This host draws a field's selected words in `selectionTextColor`;
        // one from before refuses a tree with it.
        "selectedText": true,
        // This host draws a highlight's words in its `textColor`; one from
        // before refuses a tree with it.
        "highlightText": true,
        // This host takes the `focus` and `blur` lines (`focus/driver.rs`).
        "focusCommands": true,
        // This host sends `focus` events to a view or field with
        // `onFocusChange` (`focus/report.rs`); one from before refuses it.
        "focusEvents": true,
        // Home and End move to a focus group's first and last member.
        "groupEnds": true,
        // This host takes the roles, states (`checked: "mixed"`, `pressed`,
        // `invalid`, …), `value`, relations by `nativeId` and
        // `onAccessAction` of `access/roles.rs` and `access/relations.rs`;
        // one from before refuses a tree with any of them.
        "accessRoles": true,
        // This host draws `pressedBackground`, `hoverBorderColor`,
        // `pressedBorderColor` and a text's `hoverColor` itself (`render/looks.rs`).
        "stateLooks": true,
        // This host draws a text's `tabular` figures (`tnum`, `fonts.rs`);
        // one from before refuses a tree with it.
        "tabularFigures": true,
        // This host takes the `windowControls` line: a unified window's
        // controls hidden or shown again (`Window::set_window_controls_visible`).
        "windowControls": true,
        // This host takes the `windowControlsOrigin` line: the controls
        // placed by the app (`Window::set_window_controls_origin`); the
        // `chrome` event says `movable` where the platform does it.
        "windowControlsOrigin": true,
    });
    // This host takes a view's `pressOnRelease` (a button let go over it
    // presses it though the press began elsewhere) and `passRightPress` (an
    // outside's right press goes on to what is under it once the outside has
    // gone, `press.rs`); one from before refuses them. Set here: the literal
    // above is at `json!`'s recursion limit.
    protocol["pressOnRelease"] = true.into();
    protocol["passRightPress"] = true.into();
    // This host shows a view's `cursor`; one from before refuses a tree with it.
    protocol["cursor"] = true.into();
    // It takes the `edit` line: a field cuts, copies, pastes or selects all
    // as its keys do (`focus/driver.rs`); one from before refuses the line,
    // so a driver sends it only to a host that says so.
    protocol["fieldEdits"] = true.into();
    // It takes a field's `onContextMenu`: a right press in the field says the
    // offset nearest the pointer (`selection.rs`); one from before refuses it.
    protocol["fieldMenus"] = true.into();
    // This host draws `textgrid` nodes in one paint (`text_grid.rs`).
    protocol["textGrid"] = true.into();
    // Correlated desktop requests. A platform may lack individual operations.
    protocol["desktop"] = 1.into();
    protocol["applicationMenu"] = cfg!(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows"
    ))
    .into();
    protocol["windowPlacement"] = cfg!(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows"
    ))
    .into();
    protocol["desktopEvents"] = true.into();
    protocol["clipboardFormats"] = true.into();
    protocol["desktopActions"] = true.into();
    #[cfg(target_os = "macos")]
    {
        protocol["windowSharing"] = true.into();
        protocol["popupMenu"] = true.into();
    }
    write_line(&protocol);
    // `MIRIN_METAL_DEFERRED=1`: start GPUI now, open the window when the
    // driver's `{"open": {...}}` line comes (a host kept warm), and hide and
    // open it again as often as the driver asks (a resident host).
    let deferred = std::env::var("MIRIN_METAL_DEFERRED").is_ok_and(|v| v == "1");
    let (update_tx, update_rx) = mpsc::channel::<DriverMessage>();
    let (host_tx, host_rx) = mpsc::channel::<HostMessage>();
    let sink = if deferred {
        WindowSink::Deferred(host_tx)
    } else {
        WindowSink::Shown(update_tx)
    };
    let (event_tx, event_rx) = mpsc::channel::<NativeUiEvent>();

    let capabilities = requested_capabilities();
    #[cfg(target_os = "linux")]
    let toplevels = capabilities
        .iter()
        .any(|name| name == "shell.toplevels")
        .then(start_toplevels)
        .flatten();
    #[cfg(not(target_os = "linux"))]
    if !capabilities.is_empty() {
        eprintln!("[mirin-metal-host] capabilities are Linux only; ignoring them");
    }

    // A lock surface whose driver goes away exits at once, still locked: the
    // session must never unlock because a lock screen crashed.
    let lock_surface = std::env::var("MIRIN_METAL_SURFACE")
        .is_ok_and(|json| matches!(parse_surface(&json, ""), Ok(Surface::Lock { .. })));

    // stdin → tree updates. EOF means the driver went away; the window simply
    // stops updating (closing it quits the process).
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let started = std::time::Instant::now();
            let parsed = parse_host_line(&line);
            mirin_metal::trace::log(format_args!(
                "line parsed ({} KB) in {:.2}ms",
                line.len() / 1024,
                started.elapsed().as_secs_f64() * 1000.0
            ));
            match parsed {
                Ok(line @ (HostLine::Open(_) | HostLine::Hide | HostLine::Window(_))) => {
                    if !sink.send(line) {
                        break;
                    }
                }
                #[cfg(target_os = "linux")]
                Ok(HostLine::Toplevel(command)) => match &toplevels {
                    Some(toplevels) => {
                        if let Err(error) = toplevels.perform(command) {
                            eprintln!("[mirin-metal-host] toplevel action failed: {error}");
                        }
                    }
                    None => eprintln!(
                        "[mirin-metal-host] rejected line: toplevel actions need the shell.toplevels capability"
                    ),
                },
                Err(error) => eprintln!("[mirin-metal-host] rejected line: {error}"),
            }
        }
        if lock_surface {
            std::process::exit(0);
        }
    });

    // interaction events → stdout.
    std::thread::spawn(move || {
        while let Ok(event) = event_rx.recv() {
            let line = event_line(&event);
            if !write_line(&line) {
                break;
            }
        }
    });

    if deferred {
        run_deferred(initial_tree, host_rx, event_tx);
        return;
    }
    let size = std::env::var("MIRIN_METAL_SIZE")
        .ok()
        .as_deref()
        .and_then(parse_size);
    let options = window_options(
        std::env::var("MIRIN_METAL_TITLE").unwrap_or_else(|_| "mirin metal".into()),
        std::env::var("MIRIN_METAL_APP_ID").ok(),
        size,
        std::env::var("MIRIN_METAL_SURFACE").ok().as_deref(),
        std::env::var("MIRIN_METAL_TITLEBAR").ok().as_deref(),
    )
    .and_then(|options| {
        Ok(NativeUiOptions {
            ask_to_close: asks_to_close(std::env::var("MIRIN_METAL_CLOSE").ok().as_deref())?,
            min_size: min_size(std::env::var("MIRIN_METAL_MIN_SIZE").ok().as_deref())?,
            ..options
        })
    })
    .unwrap_or_else(|error| {
        eprintln!("[mirin-metal] {error}");
        std::process::exit(2);
    });
    let initial = initial_tree(&options);
    run(options, initial, update_rx, event_tx);
}

/// `WxH` in logical px (`MIRIN_METAL_SIZE`, `MIRIN_METAL_MIN_SIZE`).
fn parse_size(text: &str) -> Option<(f32, f32)> {
    let (w, h) = text.split_once('x')?;
    Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
}

/// `MIRIN_METAL_MIN_SIZE=WxH`: the smallest the window may be made; unset
/// leaves it to the compositor. Anything but two sizes of at least 1 is an
/// error.
fn min_size(value: Option<&str>) -> Result<Option<(f32, f32)>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    parse_size(value)
        .filter(|(w, h)| w.is_finite() && h.is_finite() && *w >= 1.0 && *h >= 1.0)
        .map(Some)
        .ok_or_else(|| format!("MIRIN_METAL_MIN_SIZE: expected WxH, got `{value}`"))
}

/// `MIRIN_METAL_CLOSE`: `ask` hands a close from outside to the driver
/// (`close-request`) instead of closing; `now`, or nothing, closes at once.
fn asks_to_close(value: Option<&str>) -> Result<bool, String> {
    match value {
        None | Some("now") => Ok(false),
        Some("ask") => Ok(true),
        Some(other) => Err(format!(
            "MIRIN_METAL_CLOSE: expected `ask` or `now`, got `{other}`"
        )),
    }
}

/// A window's options from what the driver said (environment or `open` line).
fn window_options(
    title: String,
    app_id: Option<String>,
    size: Option<(f32, f32)>,
    surface: Option<&str>,
    title_bar: Option<&str>,
) -> Result<NativeUiOptions, String> {
    // `surface` opens a layer-shell surface (a panel, a dock) instead of a
    // window; the shape is `windows.*.surface` in docs/api-design.md §1a.
    let surface = surface
        .map(|json| {
            parse_surface(json, &title).map_err(|error| format!("MIRIN_METAL_SURFACE: {error}"))
        })
        .transpose()?;
    // `unified` puts the app's own toolbar in the title bar where the
    // compositor supports it (Dashi); anything but `standard` and `unified`
    // is an error.
    let title_bar = title_bar
        .map(|value| {
            TitleBar::parse(value).map_err(|error| format!("MIRIN_METAL_TITLEBAR: {error}"))
        })
        .transpose()?
        .unwrap_or(TitleBar::Standard);
    // Surfaces may be thin (a 28px menu bar); windows keep a usable minimum,
    // and a smaller one is raised to it, not thrown out for the 800×600
    // default. An alert sized to its text is short (about 150 tall), so the
    // height's floor is lower than the width's.
    let (min_width, min_height) = if surface.is_some() {
        (1.0, 1.0)
    } else {
        (200.0, 100.0)
    };
    let (width, height) = size
        .filter(|(w, h)| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0)
        .map(|(w, h)| (w.max(min_width), h.max(min_height)))
        .unwrap_or((
            NativeUiOptions::default().width,
            NativeUiOptions::default().height,
        ));
    Ok(NativeUiOptions {
        title: title.into(),
        // The app id names the app to the compositor (`dev.dashi.files`).
        app_id: app_id.filter(|id| !id.is_empty()),
        width,
        height,
        surface,
        title_bar,
        ask_to_close: false,
        min_size: None,
    })
}

/// Until the driver's first tree: a dark window, or nothing for a surface
/// (a dock must not flash an opaque block).
fn initial_tree(options: &NativeUiOptions) -> mirin_metal::NodeSpec {
    let initial = if options.surface.is_some() {
        r##"{"type":"view","props":{"fill":true}}"##
    } else {
        r##"{"type":"view","props":{"fill":true,"background":"#111114"}}"##
    };
    parse_tree(initial).expect("static initial tree is valid JSON")
}

#[cfg(test)]
mod line_tests {
    use super::{parse_host_line, HostLine};

    #[test]
    fn desktop_notifications_do_not_impersonate_node_events() {
        use mirin_metal::{DisplayChange, EventKind, NativeUiEvent};
        use serde_json::json;
        let emit = |kind| {
            super::event_line(&NativeUiEvent {
                kind,
                node_id: "root".into(),
                bounds: None,
            })
        };
        assert_eq!(emit(EventKind::SystemSleep), json!({"type":"systemSleep"}));
        assert_eq!(emit(EventKind::SystemWake), json!({"type":"systemWake"}));
        assert_eq!(
            emit(EventKind::DisplayChange {
                kind: DisplayChange::Removed,
                id: 0
            }),
            json!({"type":"displayChange","kind":"removed","id":0})
        );
    }

    #[test]
    fn a_settle_is_a_simulation_line() {
        use mirin_metal::{DriverMessage, SimCommand};
        assert_eq!(
            super::parse_line(r#"{"sim":{"kind":"settle"}}"#),
            Ok(DriverMessage::Sim(SimCommand::Settle))
        );
    }

    #[test]
    fn the_driver_moves_the_keyboard_and_hears_where_it_went() {
        use mirin_metal::{DriverMessage, EventKind, FieldEdit, FocusCommand, NativeUiEvent};
        let focus = |line: &str| match parse_host_line(line) {
            Ok(HostLine::Window(DriverMessage::Focus(command))) => Some(command),
            _ => None,
        };
        assert_eq!(
            focus(r#"{"focus":{"id":"12","visible":true}}"#),
            Some(FocusCommand::Focus {
                id: "12".into(),
                visible: Some(true),
            })
        );
        assert_eq!(
            focus(r#"{"focus":{"id":"12"}}"#),
            Some(FocusCommand::Focus {
                id: "12".into(),
                visible: None,
            })
        );
        assert_eq!(
            focus(r#"{"blur":{"id":"12"}}"#),
            Some(FocusCommand::Blur { id: "12".into() })
        );
        assert_eq!(
            focus(r#"{"edit":{"id":"12","command":"selectAll"}}"#),
            Some(FocusCommand::Edit {
                id: "12".into(),
                command: FieldEdit::SelectAll,
            })
        );
        assert!(parse_host_line(r#"{"edit":{"id":"12","command":"undo"}}"#).is_err());
        assert!(parse_host_line(r#"{"focus":{"id":"12","preventScroll":true}}"#).is_err());
        assert!(parse_host_line(r#"{"blur":{}}"#).is_err());
        let line = super::event_line(&NativeUiEvent {
            node_id: "12".into(),
            kind: EventKind::Focus {
                focused: true,
                visible: false,
            },
            bounds: None,
        });
        assert_eq!(
            line,
            serde_json::json!({"type":"focus","nodeId":"12","focused":true,"visible":false})
        );
        let line = super::event_line(&NativeUiEvent {
            node_id: "7".into(),
            kind: EventKind::AccessAction {
                action: mirin_metal::AccessAction::Decrement,
            },
            bounds: None,
        });
        assert_eq!(
            line,
            serde_json::json!({"type":"accessaction","nodeId":"7","value":"decrement"})
        );
    }

    #[test]
    fn the_driver_scrolls_a_view_to_an_offset_and_a_node_into_view() {
        use mirin_metal::{DriverMessage, EventKind, NativeUiEvent, ScrollCommand, ScrollPosition};
        let scroll = |line: &str| match parse_host_line(line) {
            Ok(HostLine::Window(DriverMessage::Scroll(command))) => Some(command),
            _ => None,
        };
        assert_eq!(
            scroll(r#"{"scrollTo":{"id":"12","y":240.5}}"#),
            Some(ScrollCommand::To {
                id: "12".into(),
                x: None,
                y: Some(240.5),
            })
        );
        assert_eq!(
            scroll(r#"{"scrollIntoView":{"id":"45"}}"#),
            Some(ScrollCommand::IntoView { id: "45".into() })
        );
        // An offset names an axis, and nothing else is taken.
        assert!(parse_host_line(r#"{"scrollTo":{"id":"12"}}"#).is_err());
        assert!(parse_host_line(r#"{"scrollTo":{"id":"12","y":1,"animated":true}}"#).is_err());
        assert!(parse_host_line(r#"{"scrollIntoView":{"id":"45","block":"start"}}"#).is_err());
        // What the driver hears of a view that scrolled.
        let line = super::event_line(&NativeUiEvent {
            node_id: "12".into(),
            kind: EventKind::Scroll(ScrollPosition {
                x: 0.0,
                y: 240.5,
                content_width: 400.0,
                content_height: 800.0,
                width: 400.0,
                height: 200.0,
            }),
            bounds: None,
        });
        assert_eq!(
            line,
            serde_json::json!({
                "type": "scroll", "nodeId": "12", "x": 0.0, "y": 240.5,
                "contentWidth": 400.0, "contentHeight": 800.0, "width": 400.0, "height": 200.0,
            })
        );
    }

    #[test]
    fn text_antialiasing_is_not_changed_by_a_line() {
        // It is chosen as the host starts (`MIRIN_METAL_TEXT`). A driver
        // from when a line changed it is refused, as any line the host does
        // not know is: logged, and the host goes on as it was.
        for line in [
            r#"{"textAntialiasing":"subpixel"}"#,
            r#"{"textAntialiasing":"grayscale"}"#,
            r#"{"textAntialiasing":"default"}"#,
        ] {
            assert!(parse_host_line(line).is_err(), "{line}");
        }
    }

    #[test]
    fn hide_is_a_line_of_its_own() {
        assert!(matches!(
            parse_host_line(r#"{"hide":true}"#),
            Ok(HostLine::Hide)
        ));
        assert!(parse_host_line(r#"{"hide":false}"#).is_err());
        assert!(parse_host_line(r#"{"hide":true,"now":1}"#).is_err());
    }

    #[test]
    fn a_deferred_window_takes_its_least_size_from_the_open_line() {
        let line = r#"{"open":{"title":"System Settings","width":920,"height":640,"minWidth":748,"minHeight":300}}"#;
        match parse_host_line(line) {
            Ok(HostLine::Open(options)) => assert_eq!(options.min_size, Some((748.0, 300.0))),
            _ => panic!("expected an open line"),
        }
        match parse_host_line(r#"{"open":{"title":"Menu"}}"#) {
            Ok(HostLine::Open(options)) => assert_eq!(options.min_size, None),
            _ => panic!("expected an open line"),
        }
        // The refusal names the marker, so the binary carries it for a driver to find.
        assert!(matches!(
            parse_host_line(r#"{"open":{"minWidth":748}}"#),
            Err(error) if error.contains(super::OPEN_MIN_SIZE_MARKER)
        ));
        assert!(parse_host_line(r#"{"open":{"minWidth":0,"minHeight":300}}"#).is_err());
    }

    #[test]
    fn open_may_come_again() {
        let line = r#"{"open":{"title":"Launcher","width":620,"height":520}}"#;
        for _ in 0..2 {
            match parse_host_line(line) {
                Ok(HostLine::Open(options)) => {
                    assert_eq!(options.title.as_ref(), "Launcher");
                    assert_eq!((options.width, options.height), (620.0, 520.0));
                }
                _ => panic!("expected an open line"),
            }
        }
    }
}

#[cfg(test)]
mod close_tests {
    use super::asks_to_close;

    #[test]
    fn only_ask_hands_the_close_to_the_driver() {
        assert_eq!(asks_to_close(None), Ok(false));
        assert_eq!(asks_to_close(Some("now")), Ok(false));
        assert_eq!(asks_to_close(Some("ask")), Ok(true));
        assert!(asks_to_close(Some("Ask")).is_err());
        assert!(asks_to_close(Some("")).is_err());
    }
}

#[cfg(test)]
mod window_size_tests {
    use super::{min_size, parse_host_line, window_options, HostLine};
    use mirin_metal::DriverMessage;

    #[test]
    fn a_minimum_size_is_two_sizes_or_nothing() {
        assert_eq!(min_size(None), Ok(None));
        assert_eq!(min_size(Some("274x436")), Ok(Some((274.0, 436.0))));
        assert!(min_size(Some("274")).is_err());
        assert!(min_size(Some("0x436")).is_err());
        assert!(min_size(Some("wide")).is_err());
    }

    #[test]
    fn the_app_can_resize_its_window() {
        assert!(matches!(
            parse_host_line(r#"{"size":{"width":520,"height":436}}"#),
            Ok(HostLine::Window(DriverMessage::Size(w, h))) if (w, h) == (520.0, 436.0)
        ));
        assert!(parse_host_line(r#"{"size":{"width":0,"height":436}}"#).is_err());
        assert!(parse_host_line(r#"{"size":{"width":520}}"#).is_err());
    }

    #[test]
    fn the_app_can_change_its_least_size() {
        assert!(matches!(
            parse_host_line(r#"{"minSize":{"width":498,"height":440}}"#),
            Ok(HostLine::Window(DriverMessage::MinSize(w, h))) if (w, h) == (498.0, 440.0)
        ));
        assert!(parse_host_line(r#"{"minSize":{"width":498,"height":0}}"#).is_err());
        assert!(parse_host_line(r#"{"minSize":{"width":498}}"#).is_err());
        assert!(parse_host_line(r#"{"minSize":{"width":498,"height":440,"depth":1}}"#).is_err());
    }

    #[test]
    fn a_panel_can_move_its_exclusive_zone() {
        assert!(matches!(
            parse_host_line(r#"{"exclusiveZone":42}"#),
            Ok(HostLine::Window(DriverMessage::ExclusiveZone(42)))
        ));
        // -1 asks not to be moved for other panels' zones; 0 gives the zone up.
        assert!(matches!(
            parse_host_line(r#"{"exclusiveZone":-1}"#),
            Ok(HostLine::Window(DriverMessage::ExclusiveZone(-1)))
        ));
        assert!(matches!(
            parse_host_line(r#"{"exclusiveZone":0}"#),
            Ok(HostLine::Window(DriverMessage::ExclusiveZone(0)))
        ));
        assert!(parse_host_line(r#"{"exclusiveZone":-2}"#).is_err());
        assert!(parse_host_line(r#"{"exclusiveZone":28.5}"#).is_err());
        assert!(parse_host_line(r#"{"exclusiveZone":"42"}"#).is_err());
        assert!(parse_host_line(r#"{"exclusiveZone":42,"edge":"top"}"#).is_err());
    }

    #[test]
    fn the_driver_turns_reduce_motion_on_and_off() {
        assert!(matches!(
            parse_host_line(r#"{"reduceMotion":true}"#),
            Ok(HostLine::Window(DriverMessage::ReduceMotion(true)))
        ));
        assert!(matches!(
            parse_host_line(r#"{"reduceMotion":false}"#),
            Ok(HostLine::Window(DriverMessage::ReduceMotion(false)))
        ));
        assert!(parse_host_line(r#"{"reduceMotion":1}"#).is_err());
        assert!(parse_host_line(r#"{"reduceMotion":true,"fps":2}"#).is_err());
    }

    #[test]
    fn the_driver_turns_the_caret_blink_on_and_off() {
        assert!(matches!(
            parse_host_line(r#"{"caretBlink":false}"#),
            Ok(HostLine::Window(DriverMessage::CaretBlink(false)))
        ));
        assert!(matches!(
            parse_host_line(r#"{"caretBlink":true}"#),
            Ok(HostLine::Window(DriverMessage::CaretBlink(true)))
        ));
        assert!(parse_host_line(r#"{"caretBlink":"off"}"#).is_err());
        assert!(parse_host_line(r#"{"caretBlink":true,"periodMs":900}"#).is_err());
    }

    #[test]
    fn the_driver_places_the_window_controls() {
        assert!(matches!(
            parse_host_line(r#"{"windowControlsOrigin":{"x":556,"y":8.5}}"#),
            Ok(HostLine::Window(DriverMessage::WindowControlsOrigin(Some(
                (556.0, 8.5)
            ))))
        ));
        assert!(matches!(
            parse_host_line(r#"{"windowControlsOrigin":null}"#),
            Ok(HostLine::Window(DriverMessage::WindowControlsOrigin(None)))
        ));
        assert!(parse_host_line(r#"{"windowControlsOrigin":{"x":1}}"#).is_err());
        assert!(parse_host_line(r#"{"windowControlsOrigin":{"x":1,"y":2,"z":3}}"#).is_err());
        assert!(parse_host_line(r#"{"windowControlsOrigin":[1,2]}"#).is_err());
        // The controls line is still its own.
        assert!(matches!(
            parse_host_line(r#"{"windowControls":false}"#),
            Ok(HostLine::Window(DriverMessage::WindowControls(false)))
        ));
    }

    #[test]
    fn the_driver_hides_and_shows_the_window_controls() {
        assert!(matches!(
            parse_host_line(r#"{"windowControls":false}"#),
            Ok(HostLine::Window(DriverMessage::WindowControls(false)))
        ));
        assert!(matches!(
            parse_host_line(r#"{"windowControls":true}"#),
            Ok(HostLine::Window(DriverMessage::WindowControls(true)))
        ));
        assert!(parse_host_line(r#"{"windowControls":0}"#).is_err());
        assert!(parse_host_line(r#"{"windowControls":false,"fade":1}"#).is_err());
    }

    #[test]
    fn small_windows_are_raised_to_the_minimum() {
        let options = window_options("t".into(), None, Some((420.0, 146.0)), None, None).unwrap();
        assert_eq!((options.width, options.height), (420.0, 146.0));
        let options = window_options("t".into(), None, Some((120.0, 60.0)), None, None).unwrap();
        assert_eq!((options.width, options.height), (200.0, 100.0));
        let options = window_options("t".into(), None, Some((0.0, 186.0)), None, None).unwrap();
        assert_eq!((options.width, options.height), (800.0, 600.0));
    }
}

#[cfg(test)]
mod event_tests {
    use super::event_line;
    use mirin_metal::{EventKind, Modifiers, NativeUiEvent, PointerPhase};

    #[test]
    fn a_pointer_phase_says_the_modifiers_held() {
        let line = event_line(&NativeUiEvent {
            node_id: "listing".into(),
            kind: EventKind::Pointer {
                phase: PointerPhase::Move,
                x: 12.0,
                y: 30.0,
                bounds: None,
                modifiers: Modifiers {
                    shift: true,
                    platform: true,
                    ..Modifiers::default()
                },
            },
            bounds: None,
        });
        // Named as a press and `keydown` name them: Super is `meta`.
        assert_eq!(
            line,
            serde_json::json!({
                "type": "pointer", "nodeId": "listing", "phase": "move", "x": 12.0, "y": 30.0,
                "shift": true, "ctrl": false, "alt": false, "meta": true,
            })
        );
    }
}
