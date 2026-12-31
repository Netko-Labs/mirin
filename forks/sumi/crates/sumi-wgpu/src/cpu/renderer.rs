//! mirin: a window's frames painted by the processor.

use super::atlas::CpuAtlas;
use super::changes::{Change, Last};
use super::color::Contrast;
use super::fill::Ramps;
use super::moves::Move;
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
    /// The buffer painted last, which holds the last frame whole, and what
    /// the frame being painted changes.
    painted: Option<u64>,
    change: Change,
    /// What is left of `change` to paint over the shown buffer, moved.
    painting: Change,
    moved: Option<Move>,
    size: (u32, u32),
    scratch: Vec<u32>,
    coverage: Vec<u8>,
    stamps: super::stamp::Stamps,
    /// What a pixel nothing covers holds: clear, or opaque black on an opaque window.
    ground: u32,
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
            painted: None,
            change: Change::Nothing,
            painting: Change::Nothing,
            moved: None,
            size: (0, 0),
            scratch: Vec::new(),
            coverage: Vec::new(),
            stamps: Default::default(),
            ground: 0,
        }
    }

    /// Whether the window is opaque: then every pixel is (alpha 255, what
    /// Xrgb shows), so the buffer's format never has to change with it. A
    /// compositor may keep a surface's texture across buffers of one size
    /// whatever their format (smithay 0.7's shm cache): an Xrgb frame first
    /// made the Argb ones after it opaque, black where glass should show.
    pub fn set_opaque(&mut self, opaque: bool) {
        let ground = if opaque { 0xff00_0000 } else { 0 };
        if ground != self.ground {
            self.ground = ground;
            self.forget();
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
        let frame = self.last.change(scene, bounds, &written);
        for (_, missed) in &mut self.buffers {
            missed.add(&frame.change);
        }
        self.change = frame.change.clone();
        (self.painting, self.moved) = (frame.painted, frame.moved);
        frame.change
    }

    /// Paints `scene`, the one last given to `frame`, into `buffer` where it
    /// differs from what the buffer holds. `shown` is the buffer painted
    /// before, by name, and its pixels: what this one missed before this
    /// frame is copied from it rather than painted.
    pub fn paint(
        &mut self,
        scene: &Scene,
        buffer: u64,
        canvas: &mut Canvas,
        shown: Option<(u64, &[u32])>,
    ) {
        let missed = match self.buffers.iter_mut().find(|(known, _)| *known == buffer) {
            Some((_, missed)) => std::mem::take(missed),
            None => {
                self.buffers.push((buffer, Change::Nothing));
                Change::Whole
            }
        };
        let bounds = canvas.bounds();
        let shown = shown.filter(|(known, _)| *known != buffer && Some(*known) == self.painted);
        let painted = match shown {
            Some((_, pixels)) => {
                // A move counted as the whole window still leaves what is around it.
                let is_all_painted =
                    missed == self.change && (self.moved.is_none() || missed != Change::Whole);
                let copied = self.moved.map(|moving| moving.copied()).unwrap_or_default();
                if !is_all_painted {
                    for rect in missed.rects(bounds) {
                        for rect in rect.minus(copied) {
                            canvas.copy_from(pixels, rect);
                        }
                    }
                }
                if let Some(moving) = self.moved {
                    canvas.copy_moved_from(pixels, copied, moving.by);
                }
                &self.painting
            }
            None => &missed,
        };
        self.painted = Some(buffer);
        let atlas = self.atlas.lock();
        for clip in painted.rects(bounds) {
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
                stamps: &mut self.stamps,
                ground: self.ground,
            };
            painter::paint(scene, &mut target);
        }
    }

    /// It, painting with the target's baseline loops (SSE2 on x86-64).
    #[cfg(test)]
    pub(super) fn with_baseline_loops(mut self) -> Self {
        self.rows = Rows::baseline();
        self
    }

    /// Whether the last frame was a scroll, copied.
    #[cfg(test)]
    pub(super) fn has_moved(&self) -> bool {
        self.moved.is_some()
    }

    /// The buffers are gone, or hold what is not known.
    pub fn forget(&mut self) {
        self.buffers.clear();
        self.painted = None;
        self.last.forget();
    }

    /// The frame last given to `frame` went into no buffer (none was free):
    /// the one painted before misses it too, so nothing is copied from it.
    pub fn not_painted(&mut self) {
        self.painted = None;
    }

    /// A buffer that is gone.
    pub fn forget_buffer(&mut self, buffer: u64) {
        self.buffers.retain(|(known, _)| *known != buffer);
        if self.painted == Some(buffer) {
            self.painted = None;
        }
    }
}
