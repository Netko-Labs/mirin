//! Sumi exposes an X screen as one display. Use the root window for coordinates
//! even after a window manager reparents our client into a decoration frame.
//! Ordinary Wayland toplevels cannot choose a global position or stacking level.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::xproto::{
        Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask,
        GetPropertyReply, MapState, Window,
    },
    xcb_ffi::XCBConnection,
};

use super::{Action, DesktopError, Frame, Rect};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_FRAME_EXTENTS,
        _NET_MOVERESIZE_WINDOW,
        _NET_SUPPORTED,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
    }
}

struct Client<'a> {
    connection: &'a XCBConnection,
    id: Window,
    root: Window,
    screen: u64,
    scale: f32,
    atoms: Atoms,
}

fn failed<E>(_: E) -> DesktopError {
    DesktopError::Failed
}

fn with_client<T>(
    window: &sumi::Window,
    use_client: impl FnOnce(Client<'_>) -> Result<T, DesktopError>,
) -> Result<T, DesktopError> {
    let display = window
        .display_handle()
        .map_err(|_| DesktopError::Unavailable)?;
    let handle = HasWindowHandle::window_handle(window).map_err(|_| DesktopError::Unavailable)?;
    let (RawDisplayHandle::Xcb(xcb), RawWindowHandle::Xcb(handle)) =
        (display.as_raw(), handle.as_raw())
    else {
        return Err(DesktopError::Unsupported);
    };
    let pointer = xcb.connection.ok_or(DesktopError::Unavailable)?;
    // SAFETY: The borrowed XCB display belongs to this live sumi window on
    // the UI thread. The wrapper cannot escape this call or disconnect it.
    let connection = unsafe { XCBConnection::from_raw_xcb_connection(pointer.as_ptr(), false) }
        .map_err(failed)?;
    let screen = usize::try_from(xcb.screen).map_err(failed)?;
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or(DesktopError::Unavailable)?
        .root;
    let scale = window.scale_factor();
    if !scale.is_finite() || scale <= 0.0 {
        return Err(DesktopError::Unavailable);
    }
    let attributes = connection
        .get_window_attributes(handle.window.get())
        .map_err(failed)?;
    let atoms = Atoms::new(&connection).map_err(failed)?;
    if attributes.reply().map_err(failed)?.map_state != MapState::VIEWABLE {
        return Err(DesktopError::Unavailable);
    }
    use_client(Client {
        connection: &connection,
        id: handle.window.get(),
        root,
        screen: screen as u64,
        scale,
        atoms: atoms.reply().map_err(failed)?,
    })
}

impl Client<'_> {
    fn supports(&self, required: &[Atom]) -> Result<bool, DesktopError> {
        let reply = self
            .connection
            .get_property(
                false,
                self.root,
                self.atoms._NET_SUPPORTED,
                AtomEnum::ATOM,
                0,
                4096,
            )
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        Ok(required.iter().all(|atom| {
            reply
                .value32()
                .is_some_and(|mut values| values.any(|value| value == *atom))
        }))
    }

    fn extents(&self) -> Result<[u32; 4], DesktopError> {
        let reply = self
            .connection
            .get_property(
                false,
                self.id,
                self.atoms._NET_FRAME_EXTENTS,
                AtomEnum::CARDINAL,
                0,
                4,
            )
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        decode_extents(&reply)
    }

    fn send(&self, message: Atom, data: [u32; 5]) -> Result<(), DesktopError> {
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let event = ClientMessageEvent::new(32, self.id, message, data);
        self.connection
            .send_event(false, self.root, mask, event)
            .map_err(failed)?
            .check()
            .map_err(failed)
    }
}

fn decode_extents(reply: &GetPropertyReply) -> Result<[u32; 4], DesktopError> {
    // Sumi creates an X11 window with a zero-width border. A bare server
    // or a client-decorated window may have no WM frame property.
    if reply.type_ == x11rb::NONE {
        return Ok([0; 4]);
    }
    if reply.type_ != u32::from(AtomEnum::CARDINAL)
        || reply.bytes_after != 0
        || reply.value_len != 4
    {
        return Err(DesktopError::Unavailable);
    }
    let mut values = reply.value32().ok_or(DesktopError::Unavailable)?;
    let mut result = [0; 4];
    for value in &mut result {
        *value = values
            .next()
            .filter(|&n| n <= u32::from(u16::MAX))
            .ok_or(DesktopError::Unavailable)?;
    }
    Ok(result)
}

pub(super) fn read(window: &sumi::Window, display_id: u64) -> Result<Frame, DesktopError> {
    with_client(window, |client| {
        let size = client.connection.get_geometry(client.id).map_err(failed)?;
        let origin = client
            .connection
            .translate_coordinates(client.id, client.root, 0, 0)
            .map_err(failed)?;
        let [left, right, top, bottom] = client.extents()?;
        let size = size.reply().map_err(failed)?;
        let origin = origin.reply().map_err(failed)?;
        if !origin.same_screen || size.root != client.root || display_id != client.screen {
            return Err(DesktopError::Unavailable);
        }
        Ok(Frame {
            display_id,
            bounds: Rect {
                x: (f32::from(origin.dst_x) - left as f32) / client.scale,
                y: (f32::from(origin.dst_y) - top as f32) / client.scale,
                width: (f32::from(size.width) + (left + right) as f32) / client.scale,
                height: (f32::from(size.height) + (top + bottom) as f32) / client.scale,
            },
        })
    })
}

// X11 encodes signed origins and unsigned client dimensions in 16 bits.
fn geometry(
    bounds: Rect,
    scale: f32,
    [left, right, top, bottom]: [u32; 4],
) -> Result<(i32, i32, u32, u32), DesktopError> {
    let x = (bounds.x * scale).round();
    let y = (bounds.y * scale).round();
    let width = (bounds.width * scale).round() - (left + right) as f32;
    let height = (bounds.height * scale).round() - (top + bottom) as f32;
    let coordinates = f32::from(i16::MIN)..=f32::from(i16::MAX);
    let dimensions = 1.0..=f32::from(u16::MAX);
    if !coordinates.contains(&x)
        || !coordinates.contains(&y)
        || !dimensions.contains(&width)
        || !dimensions.contains(&height)
    {
        return Err(DesktopError::Invalid);
    }
    Ok((x as i32, y as i32, width as u32, height as u32))
}

pub(super) fn place(window: &sumi::Window, frame: Frame) -> Result<Action, DesktopError> {
    with_client(window, |client| {
        // X cannot move a window between roots. Each screen may span monitors.
        if frame.display_id != client.screen {
            return Err(DesktopError::Unsupported);
        }
        let (x, y, width, height) = geometry(frame.bounds, client.scale, client.extents()?)?;
        let message = client.atoms._NET_MOVERESIZE_WINDOW;
        if client.supports(&[message])? {
            // EWMH §4.2. NorthWest gravity anchors the outer top left.
            // All four fields are supplied by an application (source 1).
            const FLAGS: u32 = 1 | (0xf << 8) | (1 << 12);
            client.send(message, [FLAGS, x as u32, y as u32, width, height])
        } else {
            let change = ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .width(width)
                .height(height);
            client
                .connection
                .configure_window(client.id, &change)
                .map_err(failed)?
                .check()
                .map_err(failed)
        }
    })?;
    Ok(Box::new(|| Ok(())))
}

pub(super) fn always_on_top(window: &sumi::Window, enabled: bool) -> Result<Action, DesktopError> {
    with_client(window, |client| {
        let state = client.atoms._NET_WM_STATE;
        let above = client.atoms._NET_WM_STATE_ABOVE;
        if !client.supports(&[state, above])? {
            return Err(DesktopError::Unsupported);
        }
        // Add or remove just ABOVE. A one-shot raise would not stay on top.
        client.send(state, [u32::from(enabled), above, 0, 1, 0])
    })?;
    Ok(Box::new(|| Ok(())))
}

#[cfg(test)]
mod tests;
