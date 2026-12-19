//! macOS embed v1 extension. Only the private control socket knows the
//! per-cast bootstrap name. Mach supplies the sender's PID and transfers
//! access to one IOSurface, never a global surface ID.
use std::ffi::CString;
use std::ptr::NonNull;
use std::sync::{mpsc::SyncSender, Arc};

use mach2::bootstrap::{bootstrap_port, bootstrap_register};
use mach2::mach_port::{
    mach_port_allocate, mach_port_deallocate, mach_port_destroy, mach_port_insert_right,
};
use mach2::message::*;
use mach2::port::{mach_port_t, MACH_PORT_DEAD, MACH_PORT_NULL, MACH_PORT_RIGHT_RECEIVE};
use mach2::traps::mach_task_self;
use objc2_core_foundation::CFRetained;
use objc2_core_video::{
    kCVPixelFormatType_32BGRA as BGRA, kCVPixelFormatType_32RGBA as RGBA, kCVReturnSuccess,
    CVPixelBuffer, CVPixelBufferCreateWithIOSurface,
};
use objc2_io_surface::IOSurfaceRef;

use super::protocol::FrameInfo;
use super::surface::{Frame, FrameImage};

#[cfg(test)]
mod tests;

pub(super) const START: u32 = 8;
const STATUS: u32 = 32;
const MESSAGE_ID: i32 = 0x544f4153;
const LETTERBOXED: i32 = 0x544f4154;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Status {
    Failed = 0,
    Ready = 1,
    Letterboxed = 2,
    Frame = 3,
}

const AUDIT: mach_msg_option_t = (MACH_RCV_TRAILER_AUDIT << 24) as mach_msg_option_t;

#[derive(Debug, Clone)]
pub(super) struct Cast {
    token: [u8; 16],
    pid: u32,
    width: u32,
    height: u32,
    sender: SyncSender<Vec<u8>>,
}

impl Cast {
    pub fn parse(data: &[u8], sender: SyncSender<Vec<u8>>) -> Option<Self> {
        let (words, token) = data.split_at_checked(12)?;
        let [pid, width, height] = words.as_chunks::<4>().0 else {
            return None;
        };
        let pid = u32::from_le_bytes(*pid);
        let width = u32::from_le_bytes(*width);
        let height = u32::from_le_bytes(*height);
        let token = token.try_into().ok()?;
        if pid == 0
            || pid > i32::MAX as u32
            || !(1..=8192).contains(&width)
            || !(1..=8192).contains(&height)
            || width * height > 16 * 1024 * 1024
        {
            return None;
        }
        Some(Self {
            token,
            pid,
            width,
            height,
            sender,
        })
    }

    pub fn status(&self, status: Status) {
        let mut data = STATUS.to_le_bytes().to_vec();
        data.extend((status as u32).to_le_bytes());
        data.extend(self.token);
        let _ = self.sender.try_send(data);
    }

    pub fn listen(&self) -> Option<Listener> {
        use std::fmt::Write as _;
        let mut name = String::from("dev.netko.toasti.");
        for byte in self.token {
            write!(name, "{byte:02x}").ok()?;
        }
        let name = CString::new(name).ok()?;
        let mut port = MACH_PORT_NULL;
        // SAFETY: The output is writable. This task owns the new receive right.
        if unsafe { mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &mut port) } != 0
        {
            return None;
        }
        let listener = Listener(port);
        // SAFETY: The receive right is live. bootstrap_register reads the
        // NUL-terminated name only during this call and copies a send right.
        unsafe {
            if mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND) != 0
                || bootstrap_register(bootstrap_port, name.as_ptr().cast_mut(), port) != 0
            {
                return None;
            }
        }
        Some(listener)
    }
}

pub(super) struct Listener(mach_port_t);

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: This owner holds the unique receive right and its local
        // send right. Destroying it wakes any blocked receive on the old cast.
        unsafe {
            mach_port_destroy(mach_task_self(), self.0);
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Message {
    header: mach_msg_header_t,
    body: mach_msg_body_t,
    surface: mach_msg_port_descriptor_t,
    trailer: mach_msg_audit_trailer_t,
}

const MESSAGE_SIZE: usize = std::mem::offset_of!(Message, trailer);
const _: () = assert!(MESSAGE_SIZE == 40);

impl Message {
    fn valid(&self, pid: u32) -> bool {
        self.header.msgh_size as usize == MESSAGE_SIZE
            && matches!(self.header.msgh_id, MESSAGE_ID | LETTERBOXED)
            && self.header.msgh_bits & MACH_MSGH_BITS_COMPLEX != 0
            && self.header.msgh_bits & MACH_MSGH_BITS_REMOTE_MASK == MACH_MSG_TYPE_MOVE_SEND_ONCE
            && !matches!(
                self.header.msgh_remote_port,
                MACH_PORT_NULL | MACH_PORT_DEAD
            )
            && self.body.msgh_descriptor_count == 1
            && !matches!(self.surface.name, MACH_PORT_NULL | MACH_PORT_DEAD)
            && self.surface.type_ == MACH_MSG_PORT_DESCRIPTOR as u8
            && self.surface.disposition == MACH_MSG_TYPE_MOVE_SEND as u8
            && self.trailer.msgh_trailer_type == MACH_MSG_TRAILER_FORMAT_0
            && self.trailer.msgh_trailer_size as usize >= size_of::<mach_msg_audit_trailer_t>()
            && self.trailer.msgh_audit.val[5] == pid
    }
}

// A receive name grants no ownership. Its Listener stays with the link.
pub(super) struct Receiver {
    port: mach_port_t,
    last: Status,
}

impl Listener {
    pub fn receiver(&self) -> Receiver {
        Receiver {
            port: self.0,
            last: Status::Ready,
        }
    }
}

impl Receiver {
    pub fn next(&mut self, cast: &Arc<Cast>, index: u32) -> Option<Frame> {
        loop {
            let mut msg = Message::default();
            // SAFETY: A zeroed, contiguous receive buffer includes space for
            // the requested kernel audit trailer. No send buffer is supplied.
            let result = unsafe {
                mach_msg(
                    std::ptr::from_mut(&mut msg).cast(),
                    MACH_RCV_MSG | AUDIT,
                    0,
                    size_of::<Message>() as u32,
                    self.port,
                    0,
                    MACH_PORT_NULL,
                )
            };
            if result == MACH_RCV_INTERRUPTED {
                continue;
            }
            if result != MACH_MSG_SUCCESS {
                return None;
            }
            let valid = msg.valid(cast.pid);
            let full = msg.header.msgh_id == MESSAGE_ID;
            let frame = if valid && full {
                import(&mut msg, cast, index)
            } else {
                None
            };
            // SAFETY: A successful receive transferred all descriptors to us.
            // import detaches only the send-once right owned by the lease.
            unsafe {
                mach_msg_destroy(std::ptr::from_mut(&mut msg).cast());
            }
            if !valid {
                continue;
            }
            if let Some(frame) = self.accept(cast, full, frame) {
                return Some(frame);
            }
        }
    }

    // A refused import loses just this image. Only a successful full
    // frame can end the wait and report a transition out of letterboxing.
    fn accept(&mut self, cast: &Cast, full: bool, frame: Option<Frame>) -> Option<Frame> {
        let status = match (full, frame.is_some()) {
            (true, false) => return None,
            (true, true) => Status::Frame,
            (false, _) => Status::Letterboxed,
        };
        if self.last != status {
            cast.status(status);
            self.last = status;
        }
        frame
    }
}

#[derive(Debug)]
struct Release {
    right: mach_port_t,
    cast: Arc<Cast>,
}

impl sumi::SurfaceLease for Release {
    fn import_failed(&self) {
        self.cast.status(Status::Failed);
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        // SAFETY: Dropping this unique send-once right notifies Chromium
        // after all retained scenes and Metal submissions have let go.
        unsafe {
            mach_port_deallocate(mach_task_self(), self.right);
        }
    }
}

#[derive(Clone)]
pub(crate) struct Surface {
    buffer: CFRetained<CVPixelBuffer>,
    release: Arc<Release>,
}

// SAFETY: This immutable IOSurface-backed CVPixelBuffer is handed from
// the receiver to the UI thread. The producer holds the write lease until
// Release drops. No code maps, mutates or exposes a writable base address.
unsafe impl Send for Surface {}

impl Surface {
    pub(super) fn paint(
        &self,
        window: &mut sumi::Window,
        bounds: sumi::Bounds<sumi::Pixels>,
        corners: sumi::Corners<sumi::Pixels>,
    ) {
        window.paint_shared_surface(
            bounds,
            corners,
            self.buffer.clone(),
            Some(self.release.clone()),
        );
    }
}

fn import(msg: &mut Message, cast: &Arc<Cast>, index: u32) -> Option<Frame> {
    let surface = IOSurfaceRef::lookup_from_mach_port(msg.surface.name)?;
    let (width, height) = (cast.width, cast.height);
    let stride = u32::try_from(surface.bytes_per_row()).ok()?;
    if surface.width() != width as usize
        || surface.height() != height as usize
        || surface.plane_count() != 0
        || !matches!(surface.pixel_format(), BGRA | RGBA)
        || surface.bytes_per_element() != 4
        || stride < width * 4
        || u64::from(stride) * u64::from(height) > surface.alloc_size() as u64
    {
        crate::trace::log(format_args!(
            "embed: refused IOSurface {}x{} format {:#x} planes {}",
            surface.width(),
            surface.height(),
            surface.pixel_format(),
            surface.plane_count()
        ));
        return None;
    }
    let mut buffer = std::ptr::null_mut();
    // SAFETY: The IOSurface is retained for the call, no attributes are
    // supplied, and the output points to writable pointer storage.
    let result = unsafe {
        CVPixelBufferCreateWithIOSurface(None, &surface, None, NonNull::from(&mut buffer))
    };
    if result != kCVReturnSuccess {
        return None;
    }
    // SAFETY: The successful Create call transfers one owned reference.
    let buffer = unsafe { CFRetained::from_raw(NonNull::new(buffer)?) };
    let right = std::mem::take(&mut msg.header.msgh_remote_port);
    msg.header.msgh_bits &= !MACH_MSGH_BITS_REMOTE_MASK;
    let release = Arc::new(Release {
        right,
        cast: cast.clone(),
    });
    let generation = u32::from_le_bytes(cast.token[..4].try_into().ok()?) | 0x8000_0000;
    let sequence = (u64::from(generation) << 32) | u64::from(index);
    crate::trace::log(format_args!(
        "embed: IOSurface {width}x{height} sequence {sequence}"
    ));
    Some(Frame {
        info: FrameInfo {
            buffer: sequence,
            sequence,
            width,
            height,
            stride,
            fourcc: surface.pixel_format(),
            offset: 0,
            modifier: 0,
        },
        image: FrameImage::Shared(Surface { buffer, release }),
    })
}
