//! The macOS embed link reads layer descriptors, receives IOSurface rights
//! or decodes JPEGs off the UI thread. A slow producer cannot block paint
//! or build an unbounded input queue.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

use super::iosurface::{self, Cast, Listener, Status};
use super::protocol::{self, FrameInfo, FromProducer, TextInput, ToProducer, VERSION};
use super::surface::{Frame, FrameImage};

const MAX_PACKET: usize = 16 * 1024 * 1024;
const MAX_PIXELS: u32 = 16 * 1024 * 1024;
const JPEG_FRAME: u32 = 6;
const CLEAR: u32 = 7;
const REMOTE_LAYER: u32 = 9;
const WATCH_PLACE: u32 = 10;

#[derive(Default)]
struct State {
    stopped: bool,
    new_peer: bool,
    /// The producer asked where it is on the desktop.
    watches_place: bool,
    stream: Option<UnixStream>,
    sender: Option<mpsc::SyncSender<Vec<u8>>>,
    frame: Option<Frame>,
    cast: Option<(Arc<Cast>, Listener)>,
    cursor: u32,
    input: Option<TextInput>,
}

pub(crate) struct Link {
    pub(crate) path: String,
    state: Arc<Mutex<State>>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

impl Link {
    pub(crate) fn open(path: String, _serial: u32, wake: Box<dyn Fn() + Send + Sync>) -> Self {
        let wake: Wake = wake.into();
        let state = Arc::new(Mutex::new(State::default()));
        let link = Self {
            path: path.clone(),
            state: state.clone(),
        };
        // Keep the test executor's waker on its own thread (see link.rs).
        if cfg!(test) {
            return link;
        }
        thread::spawn(move || {
            while !state.lock().unwrap().stopped {
                if let Ok(stream) = UnixStream::connect(&path) {
                    let _ = serve(stream, &state, &wake);
                    let mut current = state.lock().unwrap();
                    if current.stopped {
                        break;
                    }
                    *current = State::default();
                    drop(current);
                    wake();
                }
                thread::sleep(Duration::from_millis(250));
            }
        });
        link
    }

    pub(crate) fn take(&self) -> Option<Frame> {
        self.state.lock().unwrap().frame.clone()
    }

    pub(crate) fn cursor(&self) -> u32 {
        self.state.lock().unwrap().cursor
    }

    pub(crate) fn text_input(&self) -> Option<TextInput> {
        self.state.lock().unwrap().input
    }

    // A background window may not paint between disconnect and reconnect.
    pub(crate) fn new_peer(&self) -> bool {
        std::mem::take(&mut self.state.lock().unwrap().new_peer)
    }

    pub(crate) fn watches_place(&self) -> bool {
        self.state.lock().unwrap().watches_place
    }

    pub(crate) fn is_connected(&self) -> bool {
        self.state.lock().unwrap().sender.is_some()
    }

    pub(crate) fn send(&self, message: &ToProducer) {
        let state = self.state.lock().unwrap();
        if let Some(sender) = &state.sender {
            if sender.try_send(protocol::encode(message)).is_err() {
                // Losing a key release or configure leaves the peer out of
                // sync. Reconnect instead and start with a fresh configure.
                if let Some(stream) = &state.stream {
                    let _ = stream.shutdown(Shutdown::Both);
                }
            }
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap();
        state.stopped = true;
        state.cast = None;
        state.sender = None;
        if let Some(stream) = &state.stream {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn packet(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    let length = u32::from_le_bytes(bytes) as usize;
    if !(4..=MAX_PACKET).contains(&length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; length];
    reader.read_exact(&mut data)?;
    Ok(data)
}

fn start_cast(data: &[u8], state: &Arc<Mutex<State>>, wake: &Wake) -> io::Result<()> {
    let mut current = state.lock().unwrap();
    let sender = current.sender.clone().ok_or(io::ErrorKind::BrokenPipe)?;
    let cast = Arc::new(Cast::parse(data, sender).ok_or(io::ErrorKind::InvalidData)?);
    // During a resize, keep the last frame clipped to the new bounds until
    // its replacement arrives. Switching pages sends CLEAR first.
    current.cast = None;
    let Some(listener) = cast.listen() else {
        cast.status(Status::Failed);
        return Ok(());
    };
    let mut receiver = listener.receiver();
    current.cast = Some((cast.clone(), listener));
    let state = Arc::clone(state);
    let wake = wake.clone();
    let active = cast.clone();
    thread::Builder::new()
        .name("mirin-iosurface".into())
        .spawn(move || {
            for index in 1..=u32::MAX {
                let frame = receiver.next(&active, index);
                let mut current = state.lock().unwrap();
                if !current
                    .cast
                    .as_ref()
                    .is_some_and(|(now, _)| Arc::ptr_eq(now, &active))
                {
                    break;
                }
                let Some(frame) = frame else {
                    active.status(Status::Failed);
                    current.cast = None;
                    break;
                };
                current.frame = Some(frame);
                drop(current);
                wake();
            }
        })?;
    cast.status(Status::Ready);
    Ok(())
}

fn serve(mut stream: UnixStream, state: &Arc<Mutex<State>>, wake: &Wake) -> io::Result<()> {
    {
        let mut current = state.lock().unwrap();
        if current.stopped {
            return Ok(());
        }
        current.stream = Some(stream.try_clone()?);
    }
    let hello = packet(&mut stream)?;
    if protocol::parse(&hello) != Some(FromProducer::Hello { version: VERSION }) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut writer = stream.try_clone()?;
    let (sender, messages) = mpsc::sync_channel::<Vec<u8>>(256);
    thread::spawn(move || {
        for message in messages {
            if writer
                .write_all(&(message.len() as u32).to_le_bytes())
                .is_err()
                || writer.write_all(&message).is_err()
            {
                break;
            }
        }
        let _ = writer.shutdown(Shutdown::Both);
    });
    {
        let mut current = state.lock().unwrap();
        current.sender = Some(sender);
        current.new_peer = true;
        current.watches_place = false;
    }
    wake();
    loop {
        let data = packet(&mut stream)?;
        if data == CLEAR.to_le_bytes() {
            let mut current = state.lock().unwrap();
            current.cast = None;
            current.frame = None;
        } else if data == WATCH_PLACE.to_le_bytes() {
            state.lock().unwrap().watches_place = true;
        } else if data.starts_with(&iosurface::START.to_le_bytes()) {
            start_cast(&data[4..], state, wake)?;
        } else if data.starts_with(&JPEG_FRAME.to_le_bytes())
            || data.starts_with(&REMOTE_LAYER.to_le_bytes())
        {
            let frame = if data.starts_with(&REMOTE_LAYER.to_le_bytes()) {
                remote_layer(&data[4..])
            } else {
                decode(&data[4..])
            }
            .ok_or(io::ErrorKind::InvalidData)?;
            let mut current = state.lock().unwrap();
            current.cast = None;
            current.frame = Some(frame);
        } else {
            match protocol::parse(&data) {
                Some(FromProducer::Cursor { cursor }) => state.lock().unwrap().cursor = cursor,
                Some(FromProducer::TextInput(input)) => {
                    state.lock().unwrap().input = input.enabled.then_some(input)
                }
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
        wake();
    }
}

fn remote_layer(data: &[u8]) -> Option<Frame> {
    let (context, rest) = data.split_first_chunk::<4>()?;
    let (width, rest) = rest.split_first_chunk::<4>()?;
    let (height, sequence) = rest.split_first_chunk::<4>()?;
    let context = u32::from_le_bytes(*context);
    let width = u32::from_le_bytes(*width);
    let height = u32::from_le_bytes(*height);
    let sequence = u64::from_le_bytes(sequence.try_into().ok()?);
    if context == 0
        || sequence == 0
        || width > 16384
        || height > 16384
        || !(1..=64 * 1024 * 1024).contains(&width.checked_mul(height)?)
    {
        return None;
    }
    crate::trace::log(format_args!(
        "embed: CALayer {width}x{height} sequence {sequence}"
    ));
    Some(Frame {
        info: FrameInfo {
            buffer: sequence,
            sequence,
            width,
            height,
            stride: 0,
            fourcc: u32::from_le_bytes(*b"CAID"),
            offset: 0,
            modifier: 0,
        },
        image: FrameImage::Layer(context),
    })
}

fn decode(data: &[u8]) -> Option<Frame> {
    let (sequence, jpeg) = data.split_first_chunk::<8>()?;
    let sequence = u64::from_le_bytes(*sequence);
    let options = DecoderOptions::default()
        .set_max_width(8192)
        .set_max_height(8192)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    decoder.decode_headers().ok()?;
    let header = decoder.info()?;
    let (width, height) = (u32::from(header.width), u32::from(header.height));
    if !(1..=MAX_PIXELS).contains(&(width * height)) {
        return None;
    }
    let pixels = image::RgbaImage::from_raw(width, height, decoder.decode().ok()?)?;
    crate::trace::log(format_args!(
        "embed: decoded {width}x{height} sequence {sequence}"
    ));
    Some(Frame {
        info: FrameInfo {
            buffer: sequence,
            sequence,
            width,
            height,
            stride: width * 4,
            fourcc: u32::from_le_bytes(*b"JPEG"),
            offset: 0,
            modifier: 0,
        },
        image: FrameImage::Software(Arc::new(sumi::RenderImage::new([image::Frame::new(
            pixels,
        )]))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_remote_layer_metadata_before_paint() {
        let mut bytes = [u32::MAX, 1600, 1160, 1, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let frame = remote_layer(&bytes).unwrap();
        assert!(matches!(frame.image, FrameImage::Layer(u32::MAX)));
        assert_eq!(frame.info.sequence, 1);
        assert!(remote_layer(&bytes[..19]).is_none());
        bytes.push(0);
        assert!(remote_layer(&bytes).is_none());
        bytes.pop();
        for (offset, value) in [(0, 0u32), (4, 0), (4, 16385), (8, u32::MAX), (12, 0)] {
            let mut invalid = bytes.clone();
            invalid[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(remote_layer(&invalid).is_none());
        }
    }

    #[test]
    fn reads_one_message_at_a_time() {
        let mut stream = &[4, 0, 0, 0, 7, 0, 0, 0, 4, 0, 0, 0, 8, 0, 0, 0][..];
        assert_eq!(packet(&mut stream).unwrap(), CLEAR.to_le_bytes());
        assert_eq!(packet(&mut stream).unwrap(), 8u32.to_le_bytes());
    }

    fn red_pixel() -> Frame {
        let mut bytes = 42u64.to_le_bytes().to_vec();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode(&[255, 0, 0], 1, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        decode(&bytes).unwrap()
    }

    #[test]
    fn resizing_preserves_the_last_frame_until_its_replacement_arrives() {
        let (sender, _messages) = mpsc::sync_channel(1);
        let state = Arc::new(Mutex::new(State {
            sender: Some(sender),
            frame: Some(red_pixel()),
            ..State::default()
        }));
        let pid = std::process::id();
        let mut request = [pid, 800, 600].map(u32::to_le_bytes).concat();
        request.extend(pid.to_le_bytes().repeat(4));
        let wake: Wake = Arc::new(|| {});
        start_cast(&request, &state, &wake).unwrap();
        let mut current = state.lock().unwrap();
        current.cast = None;
        assert_eq!(current.frame.as_ref().unwrap().info.sequence, 42);
    }

    #[test]
    fn decodes_into_the_atlas_channel_order() {
        let frame = red_pixel();
        assert_eq!(frame.info.sequence, 42);
        assert_eq!((frame.info.width, frame.info.height), (1, 1));
        let FrameImage::Software(image) = frame.image else {
            panic!("expected JPEG pixels")
        };
        let pixel = image.as_bytes(0).unwrap();
        assert!(pixel[0] < 5 && pixel[1] < 5 && pixel[2] > 250);
        assert_eq!(pixel[3], 255);
    }

    #[test]
    fn rejects_bad_packets_before_allocating_or_drawing() {
        for n in [0, 3, MAX_PACKET as u32 + 1, u32::MAX] {
            assert_eq!(
                packet(&mut &n.to_le_bytes()[..]).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        assert!(packet(&mut &[8, 0, 0, 0, 1][..]).is_err());
        assert!(decode(&[0; 7]).is_none());
        assert!(decode(&[0; 80]).is_none());
    }
}
