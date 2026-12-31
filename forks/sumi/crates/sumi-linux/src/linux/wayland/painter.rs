//! mirin: what paints a window. The GPU, as upstream has it, or, where
//! there is no GPU, the processor (`sumi_wgpu::CpuRenderer`) into shared
//! memory (`shm.rs`): Mesa's software Vulkan would load a driver and a
//! compiler and run a whole pipeline for each frame's few pixels.
//!
//! `MIRIN_METAL_CPU_PAINT=1` paints with the processor, `0` never does; without
//! it the processor paints where the machine has no GPU to render with. A
//! window that needs what only a GPU paints (another process's buffers) is
//! handed to the GPU renderer, software or not, once.

use super::shm::Buffers;
use super::window::RawWindow;
use crate::linux::{Globals, WaylandClientStatePtr};
use std::sync::{Arc, OnceLock};
use sumi::{DevicePixels, GpuSpecs, PlatformAtlas, Scene, Size};
use sumi_wgpu::{
    Canvas, Change, CompositorGpuHint, CpuRenderer, GpuContext, PaintAtlas, Rect, WgpuRenderer,
    WgpuSurfaceConfig, wgpu,
};
use wayland_client::QueueHandle;
use wayland_client::protocol::{wl_shm, wl_surface};

/// Whether windows are painted by the processor, decided once.
pub(crate) fn paints_with_cpu() -> bool {
    static CHOSEN: OnceLock<bool> = OnceLock::new();
    *CHOSEN.get_or_init(|| {
        let chosen = match std::env::var("MIRIN_METAL_CPU_PAINT").as_deref() {
            Ok("1") => true,
            Ok("0") => false,
            _ => !super::render_node::has_gpu(),
        };
        if chosen {
            log::info!("windows are painted by the processor, without a GPU");
        }
        chosen
    })
}

/// What the GPU renderer would be made with, should the window need it.
struct Fallback {
    gpu_context: GpuContext,
    compositor_gpu: Option<CompositorGpuHint>,
    raw: RawWindow,
}

pub(crate) struct CpuPainter {
    renderer: CpuRenderer,
    atlas: Arc<PaintAtlas>,
    buffers: Buffers,
    size: (u32, u32),
    transparent: bool,
    /// What the window shows differs from the last buffer committed here.
    unshown: Change,
    /// The buffer committed last.
    shown: Option<u64>,
    surface: wl_surface::WlSurface,
    shm: wl_shm::WlShm,
    qh: QueueHandle<WaylandClientStatePtr>,
    fallback: Fallback,
}

pub(crate) enum WindowPainter {
    Gpu(WgpuRenderer),
    Cpu(Box<CpuPainter>),
}

impl WindowPainter {
    pub(crate) fn new(
        gpu_context: GpuContext,
        raw: RawWindow,
        config: WgpuSurfaceConfig,
        compositor_gpu: Option<CompositorGpuHint>,
        surface: &wl_surface::WlSurface,
        globals: &Globals,
    ) -> anyhow::Result<Self> {
        if !paints_with_cpu() {
            return Ok(Self::Gpu(WgpuRenderer::new(
                gpu_context,
                &raw,
                config,
                compositor_gpu,
            )?));
        }
        let mut renderer = CpuRenderer::new();
        renderer.set_opaque(!config.transparent);
        let atlas = Arc::new(PaintAtlas::new(renderer.sprite_atlas().clone()));
        Ok(Self::Cpu(Box::new(CpuPainter {
            renderer,
            atlas,
            buffers: Buffers::default(),
            size: (
                config.size.width.0.max(1) as u32,
                config.size.height.0.max(1) as u32,
            ),
            transparent: config.transparent,
            unshown: Change::Whole,
            shown: None,
            surface: surface.clone(),
            shm: globals.shm.clone(),
            qh: globals.qh.clone(),
            fallback: Fallback {
                gpu_context,
                compositor_gpu,
                raw,
            },
        })))
    }

    pub(crate) fn update_drawable_size(&mut self, size: Size<DevicePixels>) {
        match self {
            Self::Gpu(renderer) => renderer.update_drawable_size(size),
            Self::Cpu(cpu) => cpu.size = (size.width.0.max(1) as u32, size.height.0.max(1) as u32),
        }
    }

    pub(crate) fn set_subpixel_layout(&mut self, is_bgr: bool) {
        if let Self::Gpu(renderer) = self {
            renderer.set_subpixel_layout(is_bgr);
        }
    }

    pub(crate) fn update_transparency(&mut self, transparent: bool) {
        match self {
            Self::Gpu(renderer) => renderer.update_transparency(transparent),
            Self::Cpu(cpu) => {
                if cpu.transparent != transparent {
                    cpu.transparent = transparent;
                    cpu.renderer.set_opaque(!transparent);
                    cpu.unshown = Change::Whole;
                }
            }
        }
    }

    pub(crate) fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        match self {
            Self::Gpu(renderer) => renderer.sprite_atlas().clone(),
            Self::Cpu(cpu) => cpu.atlas.clone(),
        }
    }

    pub(crate) fn gpu_specs(&self) -> Option<GpuSpecs> {
        match self {
            Self::Gpu(renderer) => renderer.gpu_specs(),
            Self::Cpu(_) => Some(GpuSpecs {
                is_software_emulated: true,
                device_name: "processor".into(),
                driver_name: "mirin".into(),
                driver_info: String::new(),
            }),
        }
    }

    pub(crate) fn max_texture_size(&self) -> u32 {
        match self {
            Self::Gpu(renderer) => renderer.max_texture_size(),
            Self::Cpu(_) => 16384,
        }
    }

    pub(crate) fn device_lost(&self) -> bool {
        matches!(self, Self::Gpu(renderer) if renderer.device_lost())
    }

    pub(crate) fn recover(&mut self, raw: &RawWindow) -> anyhow::Result<()> {
        match self {
            Self::Gpu(renderer) => renderer.recover(raw),
            Self::Cpu(_) => Ok(()),
        }
    }

    /// Whether the window must be drawn anew, its scene made again.
    pub(crate) fn needs_redraw(&mut self) -> bool {
        match self {
            Self::Gpu(renderer) => renderer.needs_redraw(),
            Self::Cpu(_) => false,
        }
    }

    /// Paints and commits `scene`; whether it was shown.
    pub(crate) fn draw(&mut self, scene: &Scene) -> bool {
        let cpu = match self {
            Self::Gpu(renderer) => return renderer.draw(scene),
            Self::Cpu(cpu) => cpu,
        };
        if CpuRenderer::can_paint(scene) && !cpu.atlas.wants_gpu() {
            return cpu.draw(scene);
        }
        log::warn!("a window needs a GPU to paint, and is painted by Vulkan from now on");
        let config = WgpuSurfaceConfig {
            size: Size {
                width: DevicePixels(cpu.size.0 as i32),
                height: DevicePixels(cpu.size.1 as i32),
            },
            transparent: cpu.transparent,
            preferred_present_mode: Some(wgpu::PresentMode::Mailbox),
        };
        let fallback = &cpu.fallback;
        match WgpuRenderer::new(
            fallback.gpu_context.clone(),
            &fallback.raw,
            config,
            fallback.compositor_gpu,
        ) {
            Ok(renderer) => {
                cpu.atlas.hand_over(renderer.sprite_atlas().clone());
                *self = Self::Gpu(renderer);
            }
            Err(error) => log::error!("no GPU renderer for the window: {error:#}"),
        }
        false
    }

    pub(crate) fn is_cpu(&self) -> bool {
        matches!(self, Self::Cpu(_))
    }
}

impl CpuPainter {
    fn draw(&mut self, scene: &Scene) -> bool {
        let (width, height) = self.size;
        let change = self.renderer.frame(scene, width, height);
        // Argb whether or not the window is opaque (`CpuRenderer::set_opaque`).
        let gone = self.buffers.fit(self.size, wl_shm::Format::Argb8888);
        if !gone.is_empty() {
            self.unshown = Change::Whole;
        }
        for buffer in gone {
            self.renderer.forget_buffer(buffer);
        }
        add(&mut self.unshown, change);
        if self.unshown == Change::Nothing {
            self.surface.commit();
            return true;
        }
        let Some((buffer, shown)) = self.buffers.free(&self.shm, &self.qh, self.shown) else {
            self.renderer.not_painted();
            return false;
        };
        let id = buffer.id;
        let shown = shown.map(|shown| (shown.id, shown.pixels_shown()));
        let mut canvas = Canvas::new(buffer.pixels(), width as usize, width, height);
        self.renderer.paint(scene, id, &mut canvas, shown);
        self.shown = Some(id);
        self.surface.attach(Some(&buffer.buffer), 0, 0);
        for rect in self
            .unshown
            .rects(Rect::new(0, 0, width as i32, height as i32))
        {
            self.surface
                .damage_buffer(rect.left, rect.top, rect.width(), rect.height());
        }
        buffer.lend();
        self.surface.commit();
        self.unshown = Change::Nothing;
        true
    }
}

fn add(into: &mut Change, change: Change) {
    *into = match (std::mem::take(into), change) {
        (Change::Whole, _) | (_, Change::Whole) => Change::Whole,
        (known, Change::Nothing) => known,
        (Change::Nothing, change) => change,
        (Change::Within(mut known), Change::Within(region)) => {
            known.add_all(&region);
            Change::Within(known)
        }
    };
}

impl Drop for CpuPainter {
    fn drop(&mut self) {
        self.buffers.clear();
    }
}
