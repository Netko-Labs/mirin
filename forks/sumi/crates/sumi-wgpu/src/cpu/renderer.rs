//! mirin: a window's frames painted by the processor.

use super::atlas::CpuAtlas;
use super::changes::{Change, Last};
use super::color::{Contrast, Ramps};
use super::painter::{self, Target};
use super::pixels::{Canvas, Rows};
use super::region::Rect;
use smallvec::SmallVec;
use std::sync::Arc;
use sumi::Scene;

/// Paints a window's scenes into the buffers it shows, each only where it
/// differs from what that buffer holds.
pub struct CpuRenderer {
    atlas: Arc<CpuAtlas>,
    last: Last,
    rows: Rows,
    ramps: Ramps,
    contrast: Contrast,
    /// Each buffer, by the caller's name for it, with what it missed.
    buffers: SmallVec<[(u64, Change); 4]>,
    size: (u32, u32),
    scratch: Vec<u32>,
    coverage: Vec<u8>,
}

impl Change {
    fn add(&mut self, other: &Change) {
        match (&mut *self, other) {
            (Change::Whole, _) | (_, Change::Nothing) => {}
            (_, Change::Whole) => *self = Change::Whole,
            (Change::Nothing, Change::Within(region)) => *self = Change::Within(region.clone()),
            (Change::Within(known), Change::Within(region)) => known.add_all(region),
        }
    }

    /// Its rectangles, in a canvas of `bounds`.
    pub fn rects(&self, bounds: Rect) -> SmallVec<[Rect; 8]> {
        match self {
            Change::Nothing => SmallVec::new(),
            Change::Within(region) => region.rects().iter().copied().collect(),
            Change::Whole => SmallVec::from_slice(&[bounds]),
        }
    }
}

impl Default for CpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuRenderer {
    pub fn new() -> Self {
        let parameters = crate::wgpu_renderer::RenderingParameters::new();
        Self {
            atlas: Arc::new(CpuAtlas::default()),
            last: Last::default(),
            rows: Rows::new(),
            ramps: Ramps::default(),
            contrast: Contrast::new(
                parameters.gamma_ratios,
                parameters.grayscale_enhanced_contrast,
            ),
            buffers: SmallVec::new(),
            size: (0, 0),
            scratch: Vec::new(),
            coverage: Vec::new(),
        }
    }

    pub fn sprite_atlas(&self) -> &Arc<CpuAtlas> {
        &self.atlas
    }

    /// Whether it paints everything `scene` has: not other processes'
    /// buffers (`PaintSurface`), nor text antialiased by subpixel, which only
    /// a GPU's atlas holds.
    pub fn can_paint(scene: &Scene) -> bool {
        scene.surfaces.is_empty() && scene.subpixel_sprites.is_empty()
    }

    /// What `scene` changes from the last frame in a window of `width` by
    /// `height`. Each buffer keeps it until it is painted.
    pub fn frame(&mut self, scene: &Scene, width: u32, height: u32) -> Change {
        if self.size != (width, height) {
            self.size = (width, height);
            self.forget();
        }
        let written = self.atlas.lock().take_written();
        let bounds = Rect::new(0, 0, width as i32, height as i32);
        let change = self.last.change(scene, bounds, &written);
        for (_, missed) in &mut self.buffers {
            missed.add(&change);
        }
        change
    }

    /// Paints `scene`, the one last given to `frame`, into `buffer` where it
    /// differs from what the buffer holds.
    pub fn paint(&mut self, scene: &Scene, buffer: u64, canvas: &mut Canvas) {
        let missed = match self.buffers.iter_mut().find(|(known, _)| *known == buffer) {
            Some((_, missed)) => std::mem::take(missed),
            None => {
                self.buffers.push((buffer, Change::Nothing));
                Change::Whole
            }
        };
        let bounds = canvas.bounds();
        let atlas = self.atlas.lock();
        for clip in missed.rects(bounds) {
            let clip = clip.intersection(bounds);
            if clip.is_empty() {
                continue;
            }
            let mut target = Target {
                canvas: &mut *canvas,
                rows: self.rows,
                clip,
                ramps: &mut self.ramps,
                contrast: &mut self.contrast,
                atlas: &atlas,
                scratch: &mut self.scratch,
                coverage: &mut self.coverage,
            };
            painter::paint(scene, &mut target);
        }
    }

    /// The buffers are gone, or hold what is not known.
    pub fn forget(&mut self) {
        self.buffers.clear();
        self.last.forget();
    }

    /// A buffer that is gone.
    pub fn forget_buffer(&mut self, buffer: u64) {
        self.buffers.retain(|(known, _)| *known != buffer);
    }
}
