//! One embed's connection to its producer: a thread that connects to the
//! producer's socket (again and again while it isn't there), reads its
//! messages and keeps the newest frame, and a writer the window sends size,
//! input and releases through.

use std::collections::HashMap;
use std::fs::File;
use std::io::IoSliceMut;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendFlags, Shutdown,
    SocketAddrUnix, SocketFlags, SocketType,
};
use sumi::{DmaBufImage, RenderImage};

use super::clipboard::{self, Request};
use super::protocol::{self, FrameInfo, FromProducer, TextInput, ToProducer, MAX_MESSAGE, VERSION};

use super::surface::{Frame, FrameImage};

/// How long to wait before connecting again to a producer that isn't there.
const RETRY: Duration = Duration::from_millis(250);

enum Buffer {
    Gpu(Arc<DmaBufImage>),
    Software(File),
}

const SHM_BGRA: u32 = u32::from_le_bytes(*b"SHM1");

// Software viz sends tightly packed BGRA, already in sumi's byte order.
// Read a snapshot on this link's thread, never mmap a peer-sized file.
// Buffers are reused, so every frame (even on a known fd) gets fresh pixels.
fn software_image(file: &File, info: FrameInfo) -> Option<Arc<RenderImage>> {
    if info.fourcc != SHM_BGRA
        || info.width == 0
        || info.height == 0
        || info.width > 16384
        || info.height > 16384
        || info.stride != info.width * 4
        || info.offset != 0
        || info.modifier != 0
    {
        return None;
    }
    let bytes = (info.stride as usize).checked_mul(info.height as usize)?;
    if bytes > 128 * 1024 * 1024 || file.metadata().ok()?.len() != bytes as u64 {
        return None;
    }
    let mut pixels = vec![0; bytes];
    file.read_exact_at(&mut pixels, 0).ok()?;
    let rgba = image::RgbaImage::from_raw(info.width, info.height, pixels)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(rgba)])))
}

#[derive(Default)]
struct State {
    connected: bool,
    newest: Option<Frame>,
    /// Whether the window has taken `newest` to paint. A frame replaced
    /// before that was never read: its buffer goes straight back.
    newest_taken: bool,
    /// Every buffer of this connection, by the producer's id.
    buffers: HashMap<u64, Buffer>,
    /// Atlas ids of buffers gone (retired, or their connection closed), for
    /// the window to release on its next paint.
    gone: Vec<u64>,
    /// The connection's socket, to write to.
    socket: Option<Arc<OwnedFd>>,
    /// The pointer's shape over the embed (`protocol::cursors`).
    cursor: u32,
    /// What has the keyboard in the producer takes text, and its caret.
    text_input: Option<TextInput>,
    /// What the producer asked of the clipboard, for the window to serve.
    clipboard: Vec<Request>,
}

/// Wakes the window when something new has arrived.
pub(crate) type Wake = Box<dyn Fn() + Send + Sync>;

pub(crate) struct Link {
    pub(crate) path: String,
    state: Arc<Mutex<State>>,
}

impl Link {
    /// Starts connecting to the producer at `path`. `serial` keeps this
    /// link's buffers apart from other links' in the window's atlas.
    pub(crate) fn open(path: String, serial: u32, wake: Wake) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        // Unit tests have no producer. Keep the test executor's waker on
        // its own thread, including when the connection is dropped.
        if cfg!(test) {
            return Self { path, state };
        }
        let weak = Arc::downgrade(&state);
        let thread_path = path.clone();
        let spawned = std::thread::Builder::new()
            .name("mirin-embed".into())
            .spawn(move || run(&thread_path, serial, &weak, &wake));
        if let Err(error) = spawned {
            eprintln!("[mirin-metal] embed {path}: no thread to connect with: {error}");
        }
        Link { path, state }
    }

    /// The newest frame, and the atlas ids of buffers gone since last asked.
    pub(crate) fn take(&self) -> (Option<Frame>, Vec<u64>) {
        let mut state = lock(&self.state);
        state.newest_taken |= state.newest.is_some();
        (state.newest.clone(), std::mem::take(&mut state.gone))
    }

    /// The pointer's shape the producer asked for (`protocol::cursors`).
    pub(crate) fn cursor(&self) -> u32 {
        lock(&self.state).cursor
    }

    /// Whether the producer takes text now, with its caret (`textInput`).
    pub(crate) fn text_input(&self) -> Option<TextInput> {
        lock(&self.state).text_input
    }

    /// What the producer asked of the clipboard since last asked.
    pub(crate) fn take_clipboard(&self) -> Vec<Request> {
        std::mem::take(&mut lock(&self.state).clipboard)
    }

    pub(crate) fn is_connected(&self) -> bool {
        lock(&self.state).connected
    }

    /// Sends `message` to the producer; dropped while it isn't connected.
    pub(crate) fn send(&self, message: &ToProducer) {
        let Some(socket) = lock(&self.state).socket.clone() else {
            return;
        };
        // A packet this small goes whole or not at all; a producer too busy
        // to read loses it, which is better than a window that waits.
        let _ = rustix::net::send(
            socket.as_fd(),
            &protocol::encode(message),
            SendFlags::NOSIGNAL | SendFlags::DONTWAIT,
        );
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // Wakes the thread from its read; it sees the state gone and ends.
        if let Some(socket) = lock(&self.state).socket.take() {
            let _ = rustix::net::shutdown(socket.as_fd(), Shutdown::Both);
        }
    }
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The atlas id of the producer's `buffer` on link `serial`.
fn atlas_id(serial: u32, buffer: u64) -> u64 {
    (u64::from(serial) << 32) | (buffer & 0xffff_ffff)
}

fn connect(path: &str) -> rustix::io::Result<OwnedFd> {
    let socket = rustix::net::socket_with(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?;
    rustix::net::connect(&socket, &SocketAddrUnix::new(path)?)?;
    Ok(socket)
}

/// The thread: connects, reads until the connection closes, and again,
/// until the link is dropped.
fn run(path: &str, serial: u32, state: &Weak<Mutex<State>>, wake: &Wake) {
    let mut announced = false;
    loop {
        let Some(shared) = state.upgrade() else {
            return;
        };
        let socket = match connect(path) {
            Ok(socket) => Arc::new(socket),
            Err(error) => {
                if !announced {
                    eprintln!("[mirin-metal] embed {path}: waiting for its producer ({error})");
                    announced = true;
                }
                drop(shared);
                std::thread::sleep(RETRY);
                continue;
            }
        };
        announced = false;
        {
            let mut locked = lock(&shared);
            locked.connected = true;
            locked.socket = Some(Arc::clone(&socket));
        }
        drop(shared);
        wake();
        read(&socket, serial, state, wake);
        let Some(shared) = state.upgrade() else {
            return;
        };
        let mut locked = lock(&shared);
        locked.connected = false;
        locked.socket = None;
        locked.newest = None;
        locked.cursor = 0;
        locked.text_input = None;
        locked.clipboard.clear();
        let gone: Vec<u64> = locked
            .buffers
            .drain()
            .filter_map(|(id, buffer)| {
                matches!(buffer, Buffer::Gpu(_)).then_some(atlas_id(serial, id))
            })
            .collect();
        locked.gone.extend(gone);
        drop(locked);
        drop(shared);
        wake();
        std::thread::sleep(RETRY);
    }
}

/// Reads messages until the connection closes or the link is dropped.
fn read(socket: &OwnedFd, serial: u32, state: &Weak<Mutex<State>>, wake: &Wake) {
    let pending = AtomicBool::new(false);
    let mut bytes = [0u8; MAX_MESSAGE];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
    loop {
        let mut ancillary = RecvAncillaryBuffer::new(&mut space);
        let received = rustix::net::recvmsg(
            socket.as_fd(),
            &mut [IoSliceMut::new(&mut bytes)],
            &mut ancillary,
            RecvFlags::CMSG_CLOEXEC,
        );
        let count = match received {
            Ok(message) if message.bytes > 0 => message.bytes,
            Ok(_) => return,
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => return,
        };
        let mut fds: Vec<OwnedFd> = Vec::new();
        for message in ancillary.drain() {
            if let RecvAncillaryMessage::ScmRights(rights) = message {
                fds.extend(rights);
            }
        }
        let Some(shared) = state.upgrade() else {
            return;
        };
        let Some(message) = protocol::parse(&bytes[..count]) else {
            eprintln!("[mirin-metal] embed: a message it doesn't know ({count} bytes)");
            continue;
        };
        let changed = {
            let mut locked = lock(&shared);
            receive(&mut locked, message, fds, serial)
        };
        if changed && !pending.swap(true, Ordering::AcqRel) {
            wake();
            pending.store(false, Ordering::Release);
        }
    }
}

/// Gives `buffer` back to the producer: the window never read it. The window
/// releases the buffers it painted itself (`surface.rs`), one paint late.
fn release(state: &State, buffer: u64) {
    crate::trace::log(format_args!("embed: buffer {buffer} released (skipped)"));
    if let Some(socket) = &state.socket {
        let _ = rustix::net::send(
            socket.as_fd(),
            &protocol::encode(&ToProducer::Release { buffer }),
            SendFlags::NOSIGNAL | SendFlags::DONTWAIT,
        );
    }
}

/// Applies one message; whether the window has something new to paint.
fn receive(state: &mut State, message: FromProducer, fds: Vec<OwnedFd>, serial: u32) -> bool {
    match message {
        FromProducer::Hello { version } => {
            if version != VERSION {
                eprintln!("[mirin-metal] embed: producer speaks version {version}, host {VERSION}");
            }
            false
        }
        FromProducer::Frame(info) => {
            if let std::collections::hash_map::Entry::Vacant(slot) =
                state.buffers.entry(info.buffer)
            {
                let Some(fd) = fds.into_iter().next() else {
                    eprintln!("[mirin-metal] embed: first frame without its descriptor");
                    release(state, info.buffer);
                    return false;
                };
                slot.insert(if info.fourcc == SHM_BGRA {
                    Buffer::Software(File::from(fd))
                } else {
                    Buffer::Gpu(Arc::new(DmaBufImage {
                        id: atlas_id(serial, info.buffer),
                        width: info.width,
                        height: info.height,
                        fourcc: info.fourcc,
                        modifier: info.modifier,
                        offset: info.offset,
                        stride: info.stride,
                        fd,
                    }))
                });
            }
            let image = match &state.buffers[&info.buffer] {
                Buffer::Gpu(image) => FrameImage::Gpu(Arc::clone(image)),
                Buffer::Software(file) => {
                    let Some(pixels) = software_image(file, info) else {
                        release(state, info.buffer);
                        return false;
                    };
                    FrameImage::Software(pixels)
                }
            };
            crate::trace::log(format_args!(
                "embed: frame {} (buffer {}) arrived",
                info.sequence, info.buffer
            ));
            let replaced = state.newest.replace(Frame { info, image });
            let taken = std::mem::replace(&mut state.newest_taken, false);
            match replaced {
                Some(skipped) if !taken && skipped.info.buffer != info.buffer => {
                    release(state, skipped.info.buffer);
                }
                _ => {}
            }
            true
        }
        FromProducer::Cursor { cursor } => std::mem::replace(&mut state.cursor, cursor) != cursor,
        FromProducer::TextInput(text_input) => {
            let now = text_input.enabled.then_some(text_input);
            std::mem::replace(&mut state.text_input, now) != now
        }
        FromProducer::ClipboardOffer { selection, hint } => {
            let (Some(selection), Some(fd)) =
                (clipboard::selection(selection), fds.into_iter().next())
            else {
                return false;
            };
            let Some(entries) = clipboard::parse_offer(File::from(fd), hint & 1 != 0) else {
                eprintln!("[mirin-metal] embed: a clipboard offer it can't read");
                return false;
            };
            state.clipboard.push(Request::Offer { selection, entries });
            true
        }
        FromProducer::ClipboardRead { selection, mime } => {
            let (Some(selection), Some(pipe)) =
                (clipboard::selection(selection), fds.into_iter().next())
            else {
                return false;
            };
            state.clipboard.push(Request::Read {
                selection,
                mime: mime.as_str().to_owned(),
                pipe,
            });
            true
        }
        FromProducer::ClipboardTypes { selection } => {
            let (Some(selection), Some(pipe)) =
                (clipboard::selection(selection), fds.into_iter().next())
            else {
                return false;
            };
            state.clipboard.push(Request::Types { selection, pipe });
            true
        }
        FromProducer::Retire { buffer } => {
            if let Some(Buffer::Gpu(_)) = state.buffers.remove(&buffer) {
                state.gone.push(atlas_id(serial, buffer));
            }
            if state
                .newest
                .as_ref()
                .is_some_and(|frame| frame.info.buffer == buffer)
            {
                state.newest = None;
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> FrameInfo {
        FrameInfo {
            buffer: 8,
            width: 2,
            height: 1,
            fourcc: SHM_BGRA,
            stride: 8,
            offset: 0,
            modifier: 0,
            sequence: 1,
        }
    }

    #[test]
    fn software_frames_snapshot_reused_buffers_and_retire() {
        let file = tempfile::tempfile().unwrap();
        let mut state = State::default();
        let mut info = sample();
        let pixels = [32, 64, 96, 255, 17, 18, 19, 255];
        file.write_all_at(&pixels, 0).unwrap();
        let first = FromProducer::Frame(info);
        assert!(receive(
            &mut state,
            first,
            vec![file.try_clone().unwrap().into()],
            1
        ));
        let FrameImage::Software(old) = state.newest.as_ref().unwrap().image.clone() else {
            panic!("software buffer sent to the GPU import path")
        };
        file.write_all_at(&[255; 8], 0).unwrap();
        info.sequence += 1;
        assert!(receive(&mut state, FromProducer::Frame(info), vec![], 1));
        let FrameImage::Software(new) = &state.newest.as_ref().unwrap().image else {
            panic!("lost the software buffer")
        };
        assert_eq!(old.as_bytes(0).unwrap(), pixels);
        assert_eq!(new.as_bytes(0).unwrap(), &[255; 8]);
        assert!(receive(
            &mut state,
            FromProducer::Retire {
                buffer: info.buffer
            },
            vec![],
            1
        ));
        assert!(state.newest.is_none() && state.gone.is_empty() && state.buffers.is_empty());
        assert!(!receive(&mut state, first, vec![], 1));
    }

    #[test]
    fn software_frames_require_packed_bgra_and_exact_size() {
        let file = tempfile::tempfile().unwrap();
        let valid = sample();
        assert!(software_image(&file, valid).is_none());
        file.set_len(8).unwrap();
        assert!(software_image(&file, valid).is_some());
        for invalid in [
            FrameInfo {
                width: u32::MAX,
                ..valid
            },
            FrameInfo { height: 0, ..valid },
            FrameInfo { stride: 4, ..valid },
            FrameInfo { offset: 4, ..valid },
            FrameInfo {
                modifier: 1,
                ..valid
            },
            FrameInfo {
                fourcc: DmaBufImage::ARGB8888,
                ..valid
            },
        ] {
            assert!(software_image(&file, invalid).is_none());
        }
        file.set_len(9).unwrap();
        assert!(software_image(&file, valid).is_none());
    }
}
