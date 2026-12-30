//! mirin: the shared-memory buffers a window painted by the processor shows
//! (`painter.rs`), a few taking turns, each mapped once.

use super::client::WaylandClientStatePtr;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wayland_client::protocol::{wl_buffer, wl_shm};
use wayland_client::{Connection, Dispatch, QueueHandle};

/// Buffers a window has at most: one shown, one being painted, one the
/// compositor may not have let go of yet.
const MOST: usize = 3;

/// Whether the compositor has let go of a buffer.
pub(crate) struct Released(Arc<AtomicBool>);

impl Dispatch<wl_buffer::WlBuffer, Released> for WaylandClientStatePtr {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        released: &Released,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            released.0.store(true, Ordering::Relaxed);
        }
    }
}

/// Memory the compositor reads a buffer's pixels from.
struct Mapping {
    pixels: *mut u32,
    len: usize,
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: `pixels` is the start of a mapping of `len` pixels that
        // only this owns; nothing points into it once it is dropped.
        unsafe { libc::munmap(self.pixels.cast(), self.len * 4) };
    }
}

pub(crate) struct Buffer {
    pub(crate) id: u64,
    pub(crate) buffer: wl_buffer::WlBuffer,
    mapping: Mapping,
    released: Arc<AtomicBool>,
}

impl Buffer {
    fn new(
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<WaylandClientStatePtr>,
        id: u64,
        size: (u32, u32),
        format: wl_shm::Format,
    ) -> Option<Self> {
        let Some((stride, bytes)) = layout(size) else {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                log::error!("a {}x{} window is past what wl_shm shares", size.0, size.1);
            }
            return None;
        };
        let len = size.0 as usize * size.1 as usize;
        // SAFETY: memfd_create takes a NUL-terminated name and flags; it returns a new fd or -1.
        let fd = unsafe { libc::memfd_create(c"mirin-window".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        // SAFETY: the fd was just created and nothing else owns it.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let file = std::fs::File::from(fd);
        file.set_len(bytes as u64).ok()?;
        // SAFETY: a new shared mapping of the whole file, which is that long.
        let pixels = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len * 4,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                std::os::fd::AsRawFd::as_raw_fd(&file),
                0,
            )
        };
        if pixels == libc::MAP_FAILED {
            return None;
        }
        let mapping = Mapping {
            pixels: pixels.cast(),
            len,
        };
        let pool = shm.create_pool(file.as_fd(), bytes, qh, ());
        let released = Arc::new(AtomicBool::new(true));
        let buffer = pool.create_buffer(
            0,
            size.0 as i32,
            size.1 as i32,
            stride,
            format,
            qh,
            Released(released.clone()),
        );
        pool.destroy();
        Some(Self {
            id,
            buffer,
            mapping,
            released,
        })
    }

    /// Its pixels, while the compositor does not read them.
    pub(crate) fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the mapping is `len` pixels long and lives as long as
        // `self`, which this borrows; the compositor reads it only once
        // it is attached, and it is attached after this borrow ends.
        unsafe { std::slice::from_raw_parts_mut(self.mapping.pixels, self.mapping.len) }
    }

    pub(crate) fn pixels_shown(&self) -> &[u32] {
        // SAFETY: as `pixels`; the compositor only reads it too.
        unsafe { std::slice::from_raw_parts(self.mapping.pixels, self.mapping.len) }
    }

    /// Hands it to the compositor until it says it is done with it.
    pub(crate) fn lend(&self) {
        self.released.store(false, Ordering::Relaxed);
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

/// A buffer's stride and length in bytes, which wl_shm takes as `i32`.
fn layout(size: (u32, u32)) -> Option<(i32, i32)> {
    let stride = i32::try_from(size.0).ok()?.checked_mul(4)?;
    let bytes = stride.checked_mul(i32::try_from(size.1).ok()?)?;
    Some((stride, bytes))
}

/// A window's buffers, all of one size and format.
#[derive(Default)]
pub(crate) struct Buffers {
    buffers: Vec<Buffer>,
    size: (u32, u32),
    format: Option<wl_shm::Format>,
    next_id: u64,
}

impl Buffers {
    /// The ids of the buffers dropped, which held another size or format.
    pub(crate) fn fit(&mut self, size: (u32, u32), format: wl_shm::Format) -> Vec<u64> {
        if self.size == size && self.format == Some(format) {
            return Vec::new();
        }
        self.size = size;
        self.format = Some(format);
        self.buffers.drain(..).map(|buffer| buffer.id).collect()
    }

    /// One the compositor does not hold, made if there are not too many,
    /// and the one named `shown` if it is another.
    pub(crate) fn free(
        &mut self,
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<WaylandClientStatePtr>,
        shown: Option<u64>,
    ) -> Option<(&mut Buffer, Option<&Buffer>)> {
        let is_free =
            |buffer: &Buffer| buffer.released.load(Ordering::Relaxed) && Some(buffer.id) != shown;
        let at = match self.buffers.iter().position(is_free) {
            Some(at) => at,
            None if self.buffers.len() < MOST => {
                self.next_id += 1;
                let buffer = Buffer::new(shm, qh, self.next_id, self.size, self.format?)?;
                self.buffers.push(buffer);
                self.buffers.len() - 1
            }
            None => return None,
        };
        let (before, rest) = self.buffers.split_at_mut(at);
        let (free, after) = rest.split_first_mut()?;
        let shown = before
            .iter()
            .chain(after.iter())
            .find(|buffer| Some(buffer.id) == shown);
        Some((free, shown))
    }

    pub(crate) fn clear(&mut self) {
        self.buffers.clear();
        self.format = None;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_buffer_past_what_wl_shm_holds_is_refused_not_wrapped() {
        assert_eq!(super::layout((1200, 720)), Some((4800, 3_456_000)));
        assert_eq!(super::layout((16384, 16384)), Some((65536, 1 << 30)));
        assert_eq!(super::layout((23171, 23171)), None);
        assert_eq!(super::layout((1 << 29, 1)), None);
        assert_eq!(super::layout((u32::MAX, 1)), None);
    }
}
