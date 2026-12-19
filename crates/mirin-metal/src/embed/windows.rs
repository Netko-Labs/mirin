//! Authenticated local byte pipe. Each fixed 36-byte message carries a TSF1
//! descriptor and lease number. No pixels pass through the input transport.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::{
    fs::OpenOptionsExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    Arc, Mutex,
};
use std::time::Duration;
use sumi::WindowsFrame;
use windows::Win32::{
    Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE},
    System::{
        Pipes::PeekNamedPipe,
        Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE},
    },
};

use super::protocol::{self, FrameInfo, TextInput, ToProducer};

#[derive(Clone)]
pub(crate) enum FrameImage {
    Native(Arc<Lease>),
}

#[derive(Clone)]
pub(crate) struct Frame {
    pub(crate) image: FrameImage,
    pub(crate) info: FrameInfo,
}

#[derive(Default)]
struct State {
    connected: bool,
    frame: Option<Frame>,
}

pub(crate) struct Link {
    pub(crate) path: String,
    state: Arc<Mutex<State>>,
    events: SyncSender<Vec<u8>>,
}

// The name can be enumerated on Windows. Only the host was given the
// additional token over its private stdio transport.
fn local_pipe(path: &str) -> Option<(&str, &str)> {
    let (name, token) = path.split_once('#')?;
    let id = name.strip_prefix(r"\\.\pipe\mirin-embed-")?;
    let hex = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
    (hex(id) && hex(token)).then_some((name, token))
}

impl Link {
    pub(crate) fn open(path: String, _serial: u32, wake: Box<dyn Fn() + Send + Sync>) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (events, rx) = mpsc::sync_channel(256);
        let link = Self {
            path,
            state: state.clone(),
            events,
        };
        let Some((name, token)) = local_pipe(&link.path) else {
            eprintln!("[mirin-metal] invalid Windows embed pipe");
            return link;
        };
        let (name, token) = (name.to_owned(), token.to_owned());
        let started = std::thread::Builder::new()
            .name("mirin-embed".into())
            .spawn(move || {
                // SECURITY_IDENTIFICATION prevents impersonation by the server.
                let pipe = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .security_qos_flags(0x10000)
                    .open(name);
                let result = pipe.and_then(|mut file| {
                    file.write_all(token.as_bytes())?;
                    state.lock().unwrap().connected = true;
                    wake();
                    exchange(file, rx, &state, &wake)
                });
                if let Err(e) = result {
                    eprintln!("[mirin-metal] Windows embed ended: {e}");
                }
                *state.lock().unwrap() = State::default();
                wake();
            });
        if let Err(e) = started {
            eprintln!("[mirin-metal] starting Windows embed: {e}");
        }
        link
    }

    pub(crate) fn is_connected(&self) -> bool {
        self.state.lock().unwrap().connected
    }
    pub(crate) fn take(&self) -> (Option<Frame>, Vec<u64>) {
        (self.state.lock().unwrap().frame.clone(), Vec::new())
    }
    pub(crate) fn cursor(&self) -> u32 {
        0
    }
    pub(crate) fn text_input(&self) -> Option<TextInput> {
        None
    }

    pub(crate) fn send(&self, message: &ToProducer) {
        if matches!(
            message,
            ToProducer::Release { .. } | ToProducer::Presented { .. }
        ) {
            return;
        }
        let _ = self.events.try_send(protocol::encode(message));
    }
}

fn exchange(
    mut file: File,
    rx: Receiver<Vec<u8>>,
    state: &Mutex<State>,
    wake: &dyn Fn(),
) -> io::Result<()> {
    let mut sequence = 0;
    let mut source = None;
    let owner = Arc::new(());
    // Releases must never compete with a burst of input for queue capacity.
    // The producer itself limits the number of outstanding leases.
    let (release, releases) = mpsc::channel();
    let mut idle = 0;
    loop {
        for (ticket, failed) in releases.try_iter() {
            write_release(&mut file, ticket, failed)?;
        }
        let mut available = 0;
        // SAFETY: file owns this pipe for the whole call. No bytes are copied,
        // and the only out pointer refers to a live u32.
        unsafe {
            PeekNamedPipe(
                HANDLE(file.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut available),
                None,
            )
        }?;
        if available >= 36 {
            let mut descriptor = [0; 36];
            file.read_exact(&mut descriptor)?;
            let word =
                |i: usize| u32::from_le_bytes(descriptor[i * 4..i * 4 + 4].try_into().unwrap());
            let ticket = word(8);
            if word(0) != 0x31465354 || !(1..=2).contains(&word(1)) || ticket == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            match duplicate(&mut source, word(2), word(3)) {
                Ok(handle) => {
                    sequence += 1;
                    let (width, height, stride, offset) = (word(4), word(5), word(6), word(7));
                    let surface = WindowsFrame {
                        owner: owner.clone(),
                        sequence,
                        handle,
                        dxgi: word(1) == 2,
                        width,
                        height,
                        stride,
                        offset,
                    };
                    let frame = Frame {
                        image: FrameImage::Native(Arc::new(Lease {
                            surface,
                            ticket,
                            release: release.clone(),
                            failed: AtomicBool::new(false),
                        })),
                        info: FrameInfo {
                            width,
                            height,
                            sequence,
                            buffer: sequence,
                            fourcc: 0,
                            stride,
                            offset,
                            modifier: 0,
                        },
                    };
                    state.lock().unwrap().frame = Some(frame);
                    wake();
                }
                Err(_) => write_release(&mut file, ticket, true)?,
            }
            idle = 0;
        }
        // Drain an already queued second frame immediately, then back off on
        // static pages. Input always wakes recv_timeout without a polling delay.
        let ms = if available >= 72 {
            0
        } else if idle < 32 {
            2
        } else {
            12
        };
        match rx.recv_timeout(Duration::from_millis(ms)) {
            Ok(bytes) => {
                idle = 0;
                for packet in std::iter::once(bytes).chain(rx.try_iter().take(64)) {
                    file.write_all(&(packet.len() as u32).to_le_bytes())?;
                    file.write_all(&packet)?;
                }
            }
            Err(RecvTimeoutError::Timeout) => idle = (idle + 1).min(32),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn duplicate(
    source: &mut Option<(u32, OwnedHandle)>,
    pid: u32,
    value: u32,
) -> io::Result<OwnedHandle> {
    if pid == 0 || pid == std::process::id() || value == 0 || value >= 0x80000000 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: only duplicate real handles in a separate process. Both
    // successful calls transfer a fresh owned handle to this process.
    unsafe {
        // Acquire PROCESS_DUP_HANDLE only once per producer. Keeping the
        // handle alive also prevents pid reuse during the stream.
        if source.as_ref().map(|(id, _)| *id) != Some(pid) {
            let process = OpenProcess(PROCESS_DUP_HANDLE, false, pid)?;
            *source = Some((pid, OwnedHandle::from_raw_handle(process.0)));
        }
        let mut copy = HANDLE::default();
        DuplicateHandle(
            HANDLE(source.as_ref().unwrap().1.as_raw_handle()),
            HANDLE(value as usize as _),
            GetCurrentProcess(),
            &mut copy,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        )?;
        Ok(OwnedHandle::from_raw_handle(copy.0))
    }
}

fn write_release(file: &mut File, ticket: u32, failed: bool) -> io::Result<()> {
    let words = [12, 30, ticket, u32::from(failed)].map(u32::to_le_bytes);
    file.write_all(words.as_flattened())
}

// Keep the most recent buffer leased for repaint after device loss. The
// worker replacing it cannot release it during an import on the UI thread.
pub(crate) struct Lease {
    surface: WindowsFrame,
    ticket: u32,
    release: mpsc::Sender<(u32, bool)>,
    failed: AtomicBool,
}

impl Lease {
    pub(crate) fn paint<E>(
        &self,
        draw: impl FnOnce(&WindowsFrame) -> Result<bool, E>,
    ) -> Result<bool, E> {
        if self.failed.load(Ordering::Acquire) {
            return Ok(false);
        }
        let result = draw(&self.surface);
        if !matches!(result, Ok(true)) && !self.failed.swap(true, Ordering::AcqRel) {
            let _ = self.release.send((self.ticket, true));
        }
        result
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if !self.failed.load(Ordering::Acquire) {
            let _ = self.release.send((self.ticket, false));
        }
    }
}
