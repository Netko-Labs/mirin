//! ICCCM selection transfers on a dedicated, unmapped X connection.
//! Incoming INCR chunks share one byte budget and one deadline.
use std::time::{Duration, Instant};

use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        xproto::{
            Atom, AtomEnum, ConnectionExt, CreateWindowAux, EventMask, PropMode, Property,
            SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
            SELECTION_NOTIFY_EVENT,
        },
        Event,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
    CURRENT_TIME, NONE,
};

use super::{failed, wait, DesktopError, Format, Offer, Result, Transfer};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD, TARGETS, UTF8_STRING, INCR, MIRIN_CLIPBOARD,
        HTML: b"text/html",
        PLAIN: b"text/plain",
        UTF8: b"text/plain;charset=utf-8",
        PNG: b"image/png",
    }
}

pub(super) struct Client {
    conn: RustConnection,
    window: Window,
    atoms: Atoms,
}

impl Client {
    pub(super) fn new() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None).map_err(|_| DesktopError::Unavailable)?;
        let root = conn.setup().roots[screen].root;
        let window = conn.generate_id().map_err(failed)?;
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(failed)?
        .check()
        .map_err(failed)?;
        let atoms = Atoms::new(&conn).map_err(failed)?.reply().map_err(failed)?;
        Ok(Self {
            conn,
            window,
            atoms,
        })
    }

    pub(super) fn request(self, format: Format) -> Result<Read> {
        let target = match format {
            Format::Html => self.atoms.HTML,
            Format::Png => self.atoms.PNG,
        };
        self.convert(target, format.limit())
    }

    fn convert(self, target: Atom, limit: usize) -> Result<Read> {
        self.conn
            .convert_selection(
                self.window,
                self.atoms.CLIPBOARD,
                target,
                self.atoms.MIRIN_CLIPBOARD,
                CURRENT_TIME,
            )
            .map_err(failed)?;
        self.conn.flush().map_err(failed)?;
        Ok(Read {
            client: self,
            target,
            limit,
        })
    }

    pub(super) fn publish(self, write: Transfer, slot: Offer) -> Result<()> {
        let a = self.atoms;
        let (targets, data, fallback) = match write {
            Transfer::WriteHtml { html, text } => (
                vec![a.TARGETS, a.HTML, a.UTF8_STRING, a.PLAIN, a.UTF8],
                html.into_bytes(),
                text.into_bytes(),
            ),
            Transfer::WriteImage(bytes) => (vec![a.TARGETS, a.PNG], bytes, Vec::new()),
            Transfer::Read(_) => return Err(DesktopError::Invalid),
        };
        // Publish only if every representation fits the server's negotiated
        // maximum ChangeProperty request, including the BIG-REQUESTS header.
        if data.len().max(fallback.len()) + 32 > self.conn.maximum_request_bytes() {
            return Err(DesktopError::Unavailable);
        }
        self.conn
            .set_selection_owner(self.window, a.CLIPBOARD, CURRENT_TIME)
            .map_err(failed)?;
        let owner = self
            .conn
            .get_selection_owner(a.CLIPBOARD)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        if owner.owner != self.window {
            return Err(DesktopError::Unavailable);
        }
        slot.serve(move || {
            while let Ok(event) = self.conn.wait_for_event() {
                match event {
                    Event::SelectionClear(event) if event.selection == a.CLIPBOARD => break,
                    Event::SelectionRequest(req) if req.selection == a.CLIPBOARD => {
                        let bytes = if req.target == a.HTML || req.target == a.PNG {
                            &data
                        } else {
                            &fallback
                        };
                        if self.send(req, &targets, bytes).is_err() {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        })
    }

    fn send(&self, req: SelectionRequestEvent, targets: &[Atom], bytes: &[u8]) -> Result<()> {
        let mut property = if req.property == NONE {
            req.target
        } else {
            req.property
        };
        if req.target == self.atoms.TARGETS {
            self.conn
                .change_property32(
                    PropMode::REPLACE,
                    req.requestor,
                    property,
                    AtomEnum::ATOM,
                    targets,
                )
                .map_err(failed)?;
        } else if targets.contains(&req.target) {
            self.conn
                .change_property8(
                    PropMode::REPLACE,
                    req.requestor,
                    property,
                    req.target,
                    bytes,
                )
                .map_err(failed)?;
        } else {
            property = NONE;
        }
        let event = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: req.time,
            requestor: req.requestor,
            selection: req.selection,
            target: req.target,
            property,
        };
        self.conn
            .send_event(false, req.requestor, EventMask::NO_EVENT, event)
            .map_err(failed)?;
        self.conn.flush().map_err(failed)
    }
}

pub(super) struct Read {
    client: Client,
    target: Atom,
    limit: usize,
}

impl Read {
    pub(super) fn receive(self) -> Result<Option<Vec<u8>>> {
        let Client {
            conn,
            window,
            atoms,
        } = self.client;
        let property = atoms.MIRIN_CLIPBOARD;
        let until = Instant::now() + Duration::from_secs(5);
        let mut incremental = false;
        let mut data = Vec::new();
        while Instant::now() < until {
            match conn.poll_for_event().map_err(failed)? {
                None => {
                    wait(conn.stream(), until)?;
                    continue;
                }
                Some(Event::SelectionNotify(event))
                    if !incremental
                        && event.selection == atoms.CLIPBOARD
                        && event.target == self.target
                        && event.requestor == window =>
                {
                    if event.property == NONE {
                        return Ok(None);
                    }
                    if event.property != property {
                        return Err(DesktopError::Failed);
                    }
                }
                Some(Event::PropertyNotify(event))
                    if incremental
                        && event.window == window
                        && event.atom == property
                        && event.state == Property::NEW_VALUE => {}
                Some(Event::Error(_)) => return Err(DesktopError::Failed),
                _ => continue,
            }
            let remaining = self.limit - data.len();
            let chunk = conn
                .get_property(
                    true,
                    window,
                    property,
                    AtomEnum::ANY,
                    0,
                    remaining.div_ceil(4) as u32,
                )
                .map_err(failed)?
                .reply()
                .map_err(failed)?;
            if !incremental
                && chunk.type_ == atoms.INCR
                && chunk.format == 32
                && chunk.value_len == 1
            {
                incremental = true;
                continue;
            }
            if chunk.type_ != self.target
                || chunk.format != 8
                || chunk.bytes_after != 0
                || chunk.value.len() > remaining
            {
                return Err(DesktopError::Failed);
            }
            data.extend_from_slice(&chunk.value);
            if !incremental || chunk.value.is_empty() {
                return Ok(Some(data));
            }
        }
        Err(DesktopError::Failed)
    }
}

#[cfg(test)]
#[path = "x11_tests.rs"]
mod tests;
