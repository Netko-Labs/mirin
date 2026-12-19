//! A local byte-mode pipe. The driver writes a little-endian length and a
//! JPEG. The host writes length-prefixed input from the usual embed protocol.
//! Only the worker touches the pipe or decodes images. A busy UI retains at
//! most one pending frame in addition to the one it painted last.
use image::{ImageFormat, ImageReader, Limits};
use std::fs::{File, OpenOptions};
use std::io::{self, Cursor, Read, Write};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::sync::{
    mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    Arc, Mutex,
};
use std::time::Duration;
use sumi::RenderImage;
use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};

use super::protocol::{self, FrameInfo, TextInput, ToProducer};

#[derive(Clone)]
pub(crate) enum FrameImage {
    Software(Arc<RenderImage>),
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
    loop {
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
        if available >= 4 {
            let mut header = [0; 4];
            file.read_exact(&mut header)?;
            let length = u32::from_le_bytes(header) as usize;
            if !(1..=16 * 1024 * 1024).contains(&length) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut jpeg = vec![0; length];
            file.read_exact(&mut jpeg)?;
            sequence += 1;
            let frame = decode(jpeg, sequence).map_err(io::Error::other)?;
            state.lock().unwrap().frame = Some(frame);
            wake();
        }
        match rx.recv_timeout(Duration::from_millis(6)) {
            Ok(bytes) => {
                // Drain a burst of keystrokes before decoding the next frame.
                for packet in std::iter::once(bytes).chain(rx.try_iter().take(64)) {
                    file.write_all(&(packet.len() as u32).to_le_bytes())?;
                    file.write_all(&packet)?;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn decode(jpeg: Vec<u8>, sequence: u64) -> image::ImageResult<Frame> {
    let mut reader = ImageReader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut pixels = reader.decode()?.into_rgba8();
    let (width, height) = pixels.dimensions();
    // sumi's software atlas accepts BGRA.
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
    }
    Ok(Frame {
        image: FrameImage::Software(Arc::new(RenderImage::new([image::Frame::new(pixels)]))),
        info: FrameInfo {
            width,
            height,
            sequence,
            buffer: sequence,
            fourcc: 0,
            stride: width * 4,
            offset: 0,
            modifier: 0,
        },
    })
}
