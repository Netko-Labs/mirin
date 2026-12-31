//! mirin: windows painted by the processor, for machines without a GPU.
//!
//! There, the shaders run on Mesa's software Vulkan: a driver and a compiler
//! loaded, threads, and the whole pipeline for a few pixels. This paints the
//! same scene straight into the memory the compositor reads (`wl_shm`), and
//! only where a frame differs from the last one:
//!
//! - `changes` compares the scenes, giving a few rectangles (`region`), and
//!   `moves` finds a scroll in them, which is copied instead of painted;
//! - `painter` goes through the scene for each rectangle, from the topmost
//!   opaque quad that covers it up;
//! - `quad`, `shadow`, `sprite`, `path` and `underline` work out pixels as
//!   `shaders.wgsl` does, rows of one colour as spans, backgrounds by `fill`;
//! - `pixels` has the loops, compiled for AVX2 and for the target's baseline.
//!
//! `shaders.wgsl` is what it must look like: `tests` hold it to that.

mod atlas;
mod changes;
mod color;
mod fill;
mod moves;
mod painter;
mod path;
mod pixels;
mod quad;
mod region;
mod renderer;
mod seen;
mod shadow;
mod sprite;
mod stamp;
mod switch;
mod underline;

#[cfg(all(test, target_os = "linux"))]
mod tests;

pub use atlas::CpuAtlas;
pub use changes::Change;
pub use pixels::Canvas;
pub use region::{Rect, Region};
pub use renderer::CpuRenderer;
pub use switch::PaintAtlas;
