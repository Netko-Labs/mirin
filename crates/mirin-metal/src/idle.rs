//! Give freed memory back to the system once a window has gone quiet.
//!
//! glibc keeps most of what a process frees for its next allocation, and a
//! host frees a good deal as it starts (the parsed shaders, the driver's
//! lines, the font scan) and after every busy spell (a large tree replaced).
//! A resident app then sits idle holding it. `malloc_trim` hands whole free
//! pages back; it runs on a background thread a few seconds after the last
//! frame, once per busy spell, and an idle window schedules nothing.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use sumi::App;

/// How long after its last frame a window counts as quiet.
const QUIET: Duration = Duration::from_secs(3);

/// A window's frames, counted so that the first quiet spell after them
/// trims the heap.
#[derive(Clone, Default)]
pub(crate) struct IdleTrim {
    frames: Rc<Cell<u64>>,
    waiting: Rc<Cell<bool>>,
}

impl IdleTrim {
    /// A frame was drawn. Starts the wait for a quiet spell unless one is
    /// already waiting (it sees this frame and waits again).
    pub(crate) fn frame_drawn(&self, cx: &App) {
        self.frames.set(self.frames.get() + 1);
        if self.waiting.replace(true) {
            return;
        }
        let this = self.clone();
        cx.spawn(async move |cx| {
            loop {
                let seen = this.frames.get();
                cx.background_executor().timer(QUIET).await;
                if this.frames.get() == seen {
                    break;
                }
            }
            this.waiting.set(false);
            cx.background_executor().spawn(async { trim() }).detach();
        })
        .detach();
    }
}

/// A deferred host draws no frame until it opens, so nothing above ever
/// trims what its start freed (the font scan, the driver's first lines).
pub(crate) fn trim_after_start(cx: &App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(QUIET).await;
        cx.background_executor().spawn(async { trim() }).detach();
    })
    .detach();
}

/// Two malloc arenas and a fixed 128 KB mmap threshold, before the engine
/// starts its threads: a busy host otherwise kept 13 MB of arenas and the
/// large buffers it freed. Race host after input: 75.9 to 69.4 MB dirty.
/// A `GLIBC_TUNABLES` that sets malloc's own wins.
pub(crate) fn shape_heap() {
    extern "C" {
        fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
    }
    const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
    const M_ARENA_MAX: std::ffi::c_int = -8;
    if std::env::var("GLIBC_TUNABLES").is_ok_and(|tunables| tunables.contains("malloc")) {
        return;
    }
    // SAFETY: glibc's `mallopt` takes plain integers and only changes how
    // later allocations are placed; nothing allocated so far moves.
    unsafe {
        mallopt(M_ARENA_MAX, 2);
        mallopt(M_MMAP_THRESHOLD, 128 << 10);
    }
}

/// Return the heap's free pages to the kernel.
fn trim() {
    extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    let started = std::time::Instant::now();
    // SAFETY: glibc's `malloc_trim` takes no pointer and may run on any
    // thread beside allocations: it locks each arena in turn and only
    // releases pages that hold no live allocation.
    let released = unsafe { malloc_trim(0) };
    crate::trace::log(format_args!(
        "idle: heap trimmed in {:.2}ms (released: {})",
        started.elapsed().as_secs_f64() * 1000.0,
        released == 1
    ));
}
