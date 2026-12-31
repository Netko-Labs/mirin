// conventions: >300 lines — upstream Zed's renderer with mirin's marked changes; split when next touched
use crate::wgpu_atlas::Rewritten;
use crate::wgpu_damage::{Area, Damage, Images};
use crate::wgpu_instances::{Gpu, Instances};
use crate::wgpu_pipelines::{PipelineCache, PipelineKey, WgpuPipelines};
use crate::wgpu_raw::{BindGroup, Buffer, Pass, Pipeline, WgpuPass, Writes};
use crate::{CompositorGpuHint, DeviceErrorState, WgpuAtlas, WgpuContext};
use anyhow::{Context as _, Result};
use bytemuck::{Pod, Zeroable};
use collections::FxHashMap;
use log::warn;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use sumi::{
    AtlasTextureId, Bounds, DevicePixels, GpuSpecs, PaintedPath, PrimitiveBatch, ScaledPixels,
    Scene, Size, get_gamma_correction_ratios, quad_depth, quad_depth_scale,
};

// mirin: frames that need nothing new go round wgpu.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
#[path = "wgpu_direct.rs"]
mod direct;

const MAX_INSTANCE_BUFFER_SIZE: u64 = 256 * 1024 * 1024;
/// mirin: the quads a frame has before its window gets a depth buffer
/// (`WgpuRendererCore::depth`). Upstream gives every window one, to skip
/// what opaque quads hide: four bytes a pixel, which for an 800 by 600
/// window spills the first 2 MiB block of GPU memory into a 4 MiB one, and
/// a pipeline more to build before the first frame. A frame of a few quads
/// has little hidden under them to skip.
const DEPTH_BUFFER_QUADS: usize = 128;

/// The shared shader logic plus the storage-buffer instance transport.
pub(crate) const STORAGE_BUFFER_SHADERS: &str = concat!(
    include_str!("shaders.wgsl"),
    include_str!("shaders_storage.wgsl"),
);

/// The same with dual-source blending, for subpixel text. The `enable`
/// directive must precede all declarations.
pub(crate) const SUBPIXEL_SHADERS: &str = concat!(
    "enable dual_source_blending;\n",
    include_str!("shaders.wgsl"),
    include_str!("shaders_storage.wgsl"),
    include_str!("shaders_subpixel.wgsl"),
);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlobalParams {
    viewport_size: [f32; 2],
    path_paint_base: u32,
    path_curve_base: u32,
    depth_scale: f32,
    quad_count: u32,
    premultiplied_alpha: u32,
    // mirin: upstream's `pad`: whether the frame is drawn without a depth
    // buffer, so the quad pass draws the opaque rectangles too.
    no_depth: u32,
}

pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

struct DepthTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PodBounds {
    origin: [f32; 2],
    size: [f32; 2],
}

impl From<Bounds<ScaledPixels>> for PodBounds {
    fn from(bounds: Bounds<ScaledPixels>) -> Self {
        Self {
            origin: [bounds.origin.x.0, bounds.origin.y.0],
            size: [bounds.size.width.0, bounds.size.height.0],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SurfaceParams {
    bounds: PodBounds,
    content_mask: PodBounds,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GammaParams {
    gamma_ratios: [f32; 4],
    grayscale_enhanced_contrast: f32,
    subpixel_enhanced_contrast: f32,
    is_bgr: u32,
    _pad: u32,
}

pub struct WgpuSurfaceConfig {
    pub size: Size<DevicePixels>,
    pub transparent: bool,
    /// Preferred presentation mode. When `Some`, the renderer will use this
    /// mode if supported by the surface, falling back to `Fifo`.
    /// When `None`, defaults to `Fifo` (VSync).
    ///
    /// Mobile platforms may prefer `Mailbox` (triple-buffering) to avoid
    /// blocking in `get_current_texture()` during lifecycle transitions.
    pub preferred_present_mode: Option<wgpu::PresentMode>,
}

pub(crate) struct WgpuBindGroupLayouts {
    pub(crate) globals: wgpu::BindGroupLayout,
    pub(crate) instances: wgpu::BindGroupLayout,
    pub(crate) path_tiles: wgpu::BindGroupLayout,
    pub(crate) texture: wgpu::BindGroupLayout,
    #[allow(dead_code)]
    surfaces: wgpu::BindGroupLayout,
}

impl WgpuBindGroupLayouts {
    // mirin: made once per context (`PipelineCache::layouts`).
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        WgpuRendererCore::create_bind_group_layouts(device)
    }
}

/// Shared GPU context reference, used to coordinate device recovery across multiple windows.
pub type GpuContext = Rc<RefCell<Option<WgpuContext>>>;

/// GPU resources that must be dropped together during device recovery.
struct WgpuResources {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    // mirin: built on first use and shared by the context's windows
    // (`wgpu_pipelines.rs`).
    pipelines: Arc<WgpuPipelines>,
    bind_group_layouts: Arc<WgpuBindGroupLayouts>,
    atlas_sampler: wgpu::Sampler,
    atlas_texture_bind_groups: FxHashMap<AtlasTextureId, CachedTextureBindGroup>,
    globals_buffer: Buffer,
    globals_bind_group: BindGroup,
    // mirin: kept from frame to frame (`wgpu_instances.rs`).
    instances: Instances,
}

struct CachedTextureBindGroup {
    texture_generation: u64,
    bind_group: BindGroup,
}

struct WgpuRendererCore {
    /// mirin: before what its frames use, so it waits for them first.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    direct: direct::Direct,
    resources: WgpuResources,
    atlas: Arc<WgpuAtlas>,
    pipeline_cache: Arc<PipelineCache>,
    gamma_offset: u64,
    max_instance_data_size: u64,
    /// mirin: the globals as last written.
    globals: Option<(GlobalParams, GammaParams)>,
    /// mirin: what each image the frames are drawn into still shows.
    images: Images,
    /// mirin: an atlas texture the last frame drew with was not there.
    lacked_texture: bool,
    /// mirin: `MIRIN_METAL_WHOLE_FRAMES=1` paints every frame whole, to tell
    /// a stale pixel from a wrong one.
    paints_whole: bool,
    rendering_params: RenderingParameters,
    is_bgr: bool,
    dual_source_blending: bool,
    transient_attachments: bool,
    adapter_info: wgpu::AdapterInfo,
    depth_texture: Option<DepthTexture>,
    /// mirin: what the pipelines in use were made for; `depth` says whether
    /// the window draws with a depth buffer yet (`DEPTH_BUFFER_QUADS`).
    pipeline_key: PipelineKey,
    /// Read by the headless renderer to create its render target.
    #[cfg(any(test, feature = "test-support"))]
    target_format: wgpu::TextureFormat,
    max_texture_size: u32,
}

/// GPU resources of a windowed renderer. A surface is only ever configured against the
/// device that owns `core`, so it cannot outlive it: there is no surface-only state.
enum RendererState {
    /// Frames can be drawn.
    Ready {
        // mirin: dropped before the surface, whose images its views are of.
        core: WgpuRendererCore,
        surface: wgpu::Surface<'static>,
    },
    /// The native surface is gone (Android `TerminateWindow`, browser context loss) but
    /// the device, pipelines, and atlas remain so `replace_surface` can resume without
    /// re-uploading cached textures.
    Unconfigured { core: WgpuRendererCore },
    /// Released by `destroy`, or dropped for a device recovery that has not succeeded yet.
    Released,
}

pub struct WgpuRenderer {
    /// Shared GPU context for device recovery coordination (unused on WASM).
    #[allow(dead_code)]
    context: Option<GpuContext>,
    /// Compositor GPU hint for adapter selection (unused on WASM).
    #[allow(dead_code)]
    compositor_gpu: Option<CompositorGpuHint>,
    state: RendererState,
    surface_config: wgpu::SurfaceConfiguration,
    atlas: Arc<WgpuAtlas>,
    transparent_alpha_mode: wgpu::CompositeAlphaMode,
    opaque_alpha_mode: wgpu::CompositeAlphaMode,
    max_texture_size: u32,
    is_bgr: bool,
    failed_frame_count: u32,
    device_errors: Arc<DeviceErrorState>,
    observed_error_generation: u64,
    last_surface_error: Option<String>,
    needs_redraw: bool,
}

impl WgpuRenderer {
    fn core(&self) -> Option<&WgpuRendererCore> {
        match &self.state {
            RendererState::Ready { core, .. } | RendererState::Unconfigured { core } => Some(core),
            RendererState::Released => None,
        }
    }

    fn core_mut(&mut self) -> Option<&mut WgpuRendererCore> {
        match &mut self.state {
            RendererState::Ready { core, .. } | RendererState::Unconfigured { core } => Some(core),
            RendererState::Released => None,
        }
    }

    /// Creates a new WgpuRenderer from raw window handles.
    ///
    /// The `gpu_context` is a shared reference that coordinates GPU context across
    /// multiple windows. The first window to create a renderer will initialize the
    /// context; subsequent windows will share it.
    ///
    /// # Safety
    /// The caller must ensure that the window handle remains valid for the lifetime
    /// of the returned renderer.
    pub fn new<W>(
        gpu_context: GpuContext,
        window: &W,
        config: WgpuSurfaceConfig,
        compositor_gpu: Option<CompositorGpuHint>,
    ) -> anyhow::Result<Self>
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync + Clone + 'static,
    {
        let window_handle = window
            .window_handle()
            .map_err(|e| anyhow::anyhow!("Failed to get window handle: {e}"))?;

        // The surface must be created with the same instance that will be used for
        // adapter selection, otherwise wgpu will panic. The caller guarantees that the
        // window handle is valid for the lifetime of this renderer. In practice, the
        // RawWindow struct is created from the native window handles and the surface is
        // dropped before the window.
        let mut ctx_ref = gpu_context.borrow_mut();
        let surface_configured = ctx_ref.is_none();
        let (context, surface) = match ctx_ref.as_mut() {
            Some(context) => {
                // mirin: `create_surface_on` gives a prepared instance the
                // window's display; without it a host's second window failed
                // with `MissingDisplayHandle`.
                let surface = create_surface_on(context, window, window_handle.as_raw())
                    .context("Failed to create surface")?;
                context.check_compatible_with_surface(&surface)?;
                (context, surface)
            }
            None => {
                let (context, surface) = create_context_vulkan_first(
                    window,
                    window_handle.as_raw(),
                    &config,
                    compositor_gpu,
                    false,
                )?;
                (ctx_ref.insert(context), surface)
            }
        };

        let atlas = Arc::new(WgpuAtlas::from_context(context));

        Self::new_internal(
            Some(Rc::clone(&gpu_context)),
            context,
            surface,
            config,
            surface_configured,
            compositor_gpu,
            atlas,
        )
    }

    /// Returns the surface configuration for `config`, along with the transparent and
    /// opaque alpha modes that the surface supports.
    pub(crate) fn surface_configuration(
        surface: &wgpu::Surface<'_>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        config: &WgpuSurfaceConfig,
    ) -> anyhow::Result<(
        wgpu::SurfaceConfiguration,
        wgpu::CompositeAlphaMode,
        wgpu::CompositeAlphaMode,
    )> {
        let surface_caps = surface.get_capabilities(adapter);
        let preferred_formats = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        ];
        let surface_format = preferred_formats
            .iter()
            .find(|f| surface_caps.formats.contains(f))
            .copied()
            .or_else(|| {
                surface_caps
                    .formats
                    .iter()
                    .find(|format| !format.has_srgb_suffix())
                    .copied()
            })
            .or_else(|| surface_caps.formats.first().copied())
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Surface reports no supported texture formats for adapter {:?}",
                    adapter.get_info().name
                )
            })?;

        let pick_alpha_mode =
            |preferences: &[wgpu::CompositeAlphaMode]| -> anyhow::Result<wgpu::CompositeAlphaMode> {
                preferences
                    .iter()
                    .find(|p| surface_caps.alpha_modes.contains(p))
                    .copied()
                    .or_else(|| surface_caps.alpha_modes.first().copied())
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "Surface reports no supported alpha modes for adapter {:?}",
                            adapter.get_info().name
                        )
                    })
            };

        let transparent_alpha_mode = pick_alpha_mode(&[
            wgpu::CompositeAlphaMode::PreMultiplied,
            wgpu::CompositeAlphaMode::Inherit,
        ])?;

        let opaque_alpha_mode = pick_alpha_mode(&[
            wgpu::CompositeAlphaMode::Opaque,
            wgpu::CompositeAlphaMode::Inherit,
        ])?;

        let alpha_mode = if config.transparent {
            transparent_alpha_mode
        } else {
            opaque_alpha_mode
        };

        let max_texture_size = device.limits().max_texture_dimension_2d;

        let requested_width = config.size.width.0 as u32;
        let requested_height = config.size.height.0 as u32;
        let clamped_width = requested_width.min(max_texture_size);
        let clamped_height = requested_height.min(max_texture_size);

        if clamped_width != requested_width || clamped_height != requested_height {
            warn!(
                "Requested surface size ({}, {}) exceeds maximum texture dimension {}. \
                 Clamping to ({}, {}). Window content may not fill the entire window.",
                requested_width, requested_height, max_texture_size, clamped_width, clamped_height
            );
        }

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: clamped_width.max(1),
            height: clamped_height.max(1),
            present_mode: config
                .preferred_present_mode
                .filter(|mode| surface_caps.present_modes.contains(mode))
                .unwrap_or(wgpu::PresentMode::Fifo),
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };

        Ok((surface_config, transparent_alpha_mode, opaque_alpha_mode))
    }

    fn new_internal(
        gpu_context: Option<GpuContext>,
        context: &WgpuContext,
        surface: wgpu::Surface<'static>,
        config: WgpuSurfaceConfig,
        surface_configured: bool,
        compositor_gpu: Option<CompositorGpuHint>,
        atlas: Arc<WgpuAtlas>,
    ) -> anyhow::Result<Self> {
        let (surface_config, transparent_alpha_mode, opaque_alpha_mode) =
            Self::surface_configuration(&surface, &context.adapter, &context.device, &config)?;
        // Adapter selection configures the surface with this same configuration when it
        // creates the context, so only configure it here when that did not happen.
        if !surface_configured {
            surface.configure(&context.device, &surface_config);
        }

        let surface_format = surface_config.format;
        let alpha_mode = surface_config.alpha_mode;
        let max_texture_size = context.device.limits().max_texture_dimension_2d;
        let core = WgpuRendererCore::new(context, atlas.clone(), surface_format, alpha_mode);

        Ok(Self {
            context: gpu_context,
            compositor_gpu,
            state: RendererState::Ready { surface, core },
            surface_config,
            atlas,
            transparent_alpha_mode,
            opaque_alpha_mode,
            max_texture_size,
            is_bgr: false,
            failed_frame_count: 0,
            device_errors: Arc::clone(context.errors()),
            observed_error_generation: 0,
            last_surface_error: None,
            needs_redraw: false,
        })
    }
}

impl WgpuRendererCore {
    fn create_bind_group_layouts(device: &wgpu::Device) -> WgpuBindGroupLayouts {
        let globals =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("globals_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: NonZeroU64::new(
                                std::mem::size_of::<GlobalParams>() as u64
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: NonZeroU64::new(
                                std::mem::size_of::<GammaParams>() as u64
                            ),
                        },
                        count: None,
                    },
                ],
            });

        let instance_data_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };

        let instances = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("instances_layout"),
            entries: &[instance_data_entry],
        });

        // Path tiles read their curves and paints too.
        let path_tiles = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("path_tiles_layout"),
            entries: &[
                instance_data_entry,
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    ..instance_data_entry
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    ..instance_data_entry
                },
            ],
        });

        let texture = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let surfaces = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("surfaces_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<SurfaceParams>() as u64
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        WgpuBindGroupLayouts {
            globals,
            instances,
            path_tiles,
            texture,
            surfaces,
        }
    }
}

impl WgpuRenderer {
    /// Records the new drawable size and reconfigures the surface when one is present.
    /// The size is kept even without GPU resources so that recovery restores it.
    pub fn update_drawable_size(&mut self, size: Size<DevicePixels>) {
        let width = size.width.0 as u32;
        let height = size.height.0 as u32;

        if width == self.surface_config.width && height == self.surface_config.height {
            return;
        }

        let clamped_width = width.min(self.max_texture_size);
        let clamped_height = height.min(self.max_texture_size);
        if clamped_width != width || clamped_height != height {
            warn!(
                "Requested surface size ({}, {}) exceeds maximum texture dimension {}. \
                 Clamping to ({}, {}). Window content may not fill the entire window.",
                width, height, self.max_texture_size, clamped_width, clamped_height
            );
        }
        self.surface_config.width = clamped_width.max(1);
        self.surface_config.height = clamped_height.max(1);

        if let RendererState::Ready { surface, core } = &mut self.state {
            core.configure(surface, &self.surface_config);
        }
    }

    pub fn set_subpixel_layout(&mut self, is_bgr: bool) {
        self.is_bgr = is_bgr;
        if let Some(core) = self.core_mut() {
            core.is_bgr = is_bgr;
        }
    }

    pub fn update_transparency(&mut self, transparent: bool) {
        let new_alpha_mode = if transparent {
            self.transparent_alpha_mode
        } else {
            self.opaque_alpha_mode
        };
        if new_alpha_mode == self.surface_config.alpha_mode {
            return;
        }
        self.surface_config.alpha_mode = new_alpha_mode;
        let format = self.surface_config.format;

        let Some(core) = self.core_mut() else {
            return;
        };
        core.rebuild_pipelines(format, new_alpha_mode);

        if let RendererState::Ready { surface, core } = &mut self.state {
            core.configure(surface, &self.surface_config);
        }
    }

    #[allow(dead_code)]
    pub fn viewport_size(&self) -> Size<DevicePixels> {
        Size {
            width: DevicePixels(self.surface_config.width as i32),
            height: DevicePixels(self.surface_config.height as i32),
        }
    }

    pub fn sprite_atlas(&self) -> &Arc<WgpuAtlas> {
        &self.atlas
    }

    pub fn supports_dual_source_blending(&self) -> bool {
        self.core().is_some_and(|core| core.dual_source_blending)
    }

    /// Returns `None` once GPU resources have been released by `destroy` or a pending
    /// device recovery.
    pub fn gpu_specs(&self) -> Option<GpuSpecs> {
        let adapter_info = &self.core()?.adapter_info;
        Some(GpuSpecs {
            is_software_emulated: adapter_info.device_type == wgpu::DeviceType::Cpu,
            device_name: adapter_info.name.clone(),
            driver_name: adapter_info.driver.clone(),
            driver_info: adapter_info.driver_info.clone(),
        })
    }

    pub fn max_texture_size(&self) -> u32 {
        self.max_texture_size
    }

    pub fn draw(&mut self, scene: &Scene) -> bool {
        // Bail out early if the surface has been unconfigured (e.g. during
        // Android background/rotation transitions).  Attempting to acquire
        // a texture from an unconfigured surface can block indefinitely on
        // some drivers (Adreno).
        let RendererState::Ready { surface, core } = &mut self.state else {
            return false;
        };

        if let Some(error) = self.last_surface_error.take().or_else(|| {
            self.device_errors
                .observe_error(&mut self.observed_error_generation)
        }) {
            self.failed_frame_count += 1;
            log::error!(
                "GPU error during frame (failure {} of 10): {error}",
                self.failed_frame_count
            );

            // TBD. Does retrying more actually help?
            if self.failed_frame_count > 10 {
                panic!("Too many consecutive GPU errors. Last error: {error}");
            } else if self.failed_frame_count > 5 {
                self.atlas.clear();
                self.needs_redraw = true;
                self.failed_frame_count = 0;
                return false;
            }
        } else {
            self.failed_frame_count = 0;
        }

        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        {
            if let Some(is_drawn) = core.draw_directly(surface, &self.surface_config, scene) {
                return is_drawn;
            }
            if !core.direct.leave(Some(surface)) {
                return false;
            }
        }

        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                // Textures must be destroyed before the surface can be reconfigured.
                drop(frame);
                core.configure(surface, &self.surface_config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                core.configure(surface, &self.surface_config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return false;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.last_surface_error = Some("Surface texture validation error".to_string());
                return false;
            }
        };

        // The acquired texture is the authority on frame dimensions; the surface
        // configuration is only a request.
        if let Err(error) = core.render_frame(scene, &frame.texture, wgpu::Color::TRANSPARENT) {
            log::error!("{error:#}");
            return false;
        }

        core.resources.queue.present(frame);
        true
    }
}

impl WgpuRendererCore {
    fn new(
        context: &WgpuContext,
        atlas: Arc<WgpuAtlas>,
        target_format: wgpu::TextureFormat,
        alpha_mode: wgpu::CompositeAlphaMode,
    ) -> Self {
        let device = Arc::clone(&context.device);
        let queue = Arc::clone(&context.queue);
        let rendering_params = RenderingParameters::new();
        let dual_source_blending = context.supports_dual_source_blending();
        // mirin: pipelines and layouts from the context's cache, built on first use.
        let pipeline_cache = context.pipeline_cache().clone();
        let bind_group_layouts = pipeline_cache.layouts(&device);
        let pipeline_key = PipelineKey {
            surface_format: target_format,
            alpha_mode,
            dual_source_blending,
            depth: false,
        };
        let pipelines = pipeline_cache.pipelines(&device, pipeline_key);
        let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform_alignment = device.limits().min_uniform_buffer_offset_alignment as u64;
        let globals_size = std::mem::size_of::<GlobalParams>() as u64;
        let gamma_size = std::mem::size_of::<GammaParams>() as u64;
        let gamma_offset = globals_size.next_multiple_of(uniform_alignment);
        let about_globals = wgpu::BufferDescriptor {
            label: Some("globals_buffer"),
            size: gamma_offset + gamma_size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        };
        let globals_buffer = Buffer::new(&device, &about_globals);
        let max_instance_data_size = device
            .limits()
            .max_buffer_size
            .min(device.limits().max_storage_buffer_binding_size)
            .min(MAX_INSTANCE_BUFFER_SIZE);
        let globals_bind_group = BindGroup::new(
            &device,
            &wgpu::BindGroupDescriptor {
                label: Some("globals_bind_group"),
                layout: &bind_group_layouts.globals,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &globals_buffer.wgpu,
                            offset: 0,
                            size: NonZeroU64::new(globals_size),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &globals_buffer.wgpu,
                            offset: gamma_offset,
                            size: NonZeroU64::new(gamma_size),
                        }),
                    },
                ],
            },
        );
        let max_texture_size = device.limits().max_texture_dimension_2d;

        Self {
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            direct: direct::Direct::new(&device),
            resources: WgpuResources {
                device,
                queue,
                pipelines,
                bind_group_layouts,
                atlas_sampler,
                atlas_texture_bind_groups: FxHashMap::default(),
                globals_buffer,
                globals_bind_group,
                instances: Instances::default(),
            },
            atlas,
            pipeline_cache,
            gamma_offset,
            max_instance_data_size,
            globals: None,
            images: Images::default(),
            lacked_texture: false,
            paints_whole: std::env::var("MIRIN_METAL_WHOLE_FRAMES").is_ok_and(|v| v == "1"),
            rendering_params,
            is_bgr: false,
            dual_source_blending,
            transient_attachments: context.supports_transient_attachments(),
            adapter_info: context.adapter.get_info(),
            depth_texture: None,
            pipeline_key,
            #[cfg(any(test, feature = "test-support"))]
            target_format,
            max_texture_size,
        }
    }

    /// mirin: the surface gets other images: none holds a frame.
    fn configure(&mut self, surface: &wgpu::Surface<'_>, config: &wgpu::SurfaceConfiguration) {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        self.direct.forget_targets();
        surface.configure(&self.resources.device, config);
        self.images.forget();
    }

    fn resources(&self) -> &WgpuResources {
        &self.resources
    }

    fn rebuild_pipelines(
        &mut self,
        surface_format: wgpu::TextureFormat,
        alpha_mode: wgpu::CompositeAlphaMode,
    ) {
        // mirin: the other set from the cache; nothing is built until drawn.
        self.pipeline_key = PipelineKey {
            surface_format,
            alpha_mode,
            ..self.pipeline_key
        };
        self.resources.pipelines = self
            .pipeline_cache
            .pipelines(&self.resources.device, self.pipeline_key);
    }

    /// mirin: whether this frame is drawn with a depth buffer: from the
    /// first frame that has `DEPTH_BUFFER_QUADS` quads on, for as long as
    /// the window lives (the set of pipelines that test depth is taken from
    /// the cache then, and built as it is drawn with). Before that the pass
    /// has no depth attachment, the opaque pass is not drawn and the quad
    /// pass draws every quad, as before upstream had a depth buffer.
    fn depth(&mut self, scene: &Scene) -> bool {
        if !self.pipeline_key.depth && scene.quads.len() >= DEPTH_BUFFER_QUADS {
            self.pipeline_key.depth = true;
            self.resources.pipelines = self
                .pipeline_cache
                .pipelines(&self.resources.device, self.pipeline_key);
        }
        self.pipeline_key.depth
    }

    fn resources_mut(&mut self) -> &mut WgpuResources {
        &mut self.resources
    }

    fn render_frame(
        &mut self,
        scene: &Scene,
        target: &wgpu::Texture,
        clear_color: wgpu::Color,
    ) -> Result<wgpu::SubmissionIndex> {
        let result = self.record_frame(scene, target, clear_color);
        if result.is_err() {
            // Queue writes are staged before encoding; flush them even if the frame fails.
            self.resources.queue.submit(std::iter::empty());
            // mirin: what they and the target hold is not known any more.
            self.resources.instances = Instances::default();
            self.images.forget();
        }
        result
    }

    /// mirin: write the globals that differ from the last frame's. Whether
    /// primitives that did not change may look different with them.
    fn write_globals(&mut self, globals: GlobalParams, to: &mut dyn Writes) -> bool {
        let gamma = GammaParams {
            gamma_ratios: self.rendering_params.gamma_ratios,
            grayscale_enhanced_contrast: self.rendering_params.grayscale_enhanced_contrast,
            subpixel_enhanced_contrast: self.rendering_params.subpixel_enhanced_contrast,
            is_bgr: self.is_bgr as u32,
            _pad: 0,
        };
        let last = self.globals.replace((globals, gamma));
        let is_same = |one: &[u8], other: &[u8]| one == other;
        let look = |globals: GlobalParams| GlobalParams {
            quad_count: 0,
            depth_scale: 0.0,
            ..globals
        };
        let (mut writes_globals, mut writes_gamma, mut looks_other) = (true, true, true);
        if let Some((last_globals, last_gamma)) = last {
            writes_globals = !is_same(
                bytemuck::bytes_of(&last_globals),
                bytemuck::bytes_of(&globals),
            );
            writes_gamma = !is_same(bytemuck::bytes_of(&last_gamma), bytemuck::bytes_of(&gamma));
            looks_other = writes_gamma
                || !is_same(
                    bytemuck::bytes_of(&look(last_globals)),
                    bytemuck::bytes_of(&look(globals)),
                );
        }
        let mut write =
            |offset, bytes: &[u8]| to.write(&self.resources.globals_buffer, offset, bytes);
        if writes_globals {
            write(0, bytemuck::bytes_of(&globals));
        }
        if writes_gamma {
            write(self.gamma_offset, bytemuck::bytes_of(&gamma));
        }
        looks_other
    }

    /// mirin: what of `target` to paint for a frame that changes `damage`,
    /// `None` for all of it. The rest of the image stays as it is.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn keep_rest(&mut self, target: &wgpu::Texture, damage: Damage) -> Option<Area> {
        use ash::vk::Handle as _;

        if self.paints_whole {
            return None;
        }
        // SAFETY: the image is not destroyed through it.
        let texture = unsafe { target.as_hal::<wgpu::hal::api::Vulkan>() }?;
        let image = unsafe { texture.raw_handle() }.as_raw();
        let kept = self.kept_image(image, damage, target.width(), target.height());
        // SAFETY: `images` knows only images this renderer painted for the
        // surface as it is configured now (`Images::forget`), so this one
        // was presented; the pass is scissored to `repaint`, inside it.
        unsafe { texture.keep(kept.map(|(kept, _)| kept)) };
        kept.map(|(_, repaint)| repaint)
    }

    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    fn keep_rest(&mut self, _target: &wgpu::Texture, _damage: Damage) -> Option<Area> {
        None
    }

    fn record_frame(
        &mut self,
        scene: &Scene,
        target: &wgpu::Texture,
        clear_color: wgpu::Color,
    ) -> Result<wgpu::SubmissionIndex> {
        anyhow::ensure!(
            target.width().max(target.height()) <= self.max_texture_size,
            "render target size {}x{} exceeds maximum texture dimension {}",
            target.width(),
            target.height(),
            self.max_texture_size
        );
        let rewritten = self.atlas.before_frame();
        let queue = self.resources.queue.clone();
        let size = [target.width(), target.height()];
        let depth = self.depth(scene);
        let (mut damage, looks_other) =
            self.write_scene(scene, &rewritten, size, depth, &mut &*queue)?;
        if self.prepare_texture_bind_groups(scene) || looks_other {
            damage = Damage::Whole;
        }
        let repaint = self.keep_rest(target, damage);
        // After `keep_rest`: the view carries what the pass may touch.
        let frame_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let size = Size {
            width: DevicePixels(target.width() as i32),
            height: DevicePixels(target.height() as i32),
        };
        let depth_view = if depth {
            self.ensure_depth_texture(size);
            let depth_texture = self.depth_texture.as_ref();
            Some(&depth_texture.context("depth texture missing")?.view)
        } else {
            None
        };

        let mut encoder =
            self.resources()
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("main_encoder"),
                });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: depth_view.map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.resources().globals_bind_group.wgpu, &[]);
            if let Some(area) = repaint {
                let (width, height) = (area.right - area.left, area.bottom - area.top);
                pass.set_scissor_rect(area.left, area.top, width, height);
            }
            let mut pass = WgpuPass {
                pass,
                width: size.width.0 as f32,
                height: size.height.0 as f32,
            };
            self.draw_scene(scene, depth, &mut pass);
        }

        let submission = self
            .resources()
            .queue
            .submit(std::iter::once(encoder.finish()));
        Ok(submission)
    }

    /// mirin: write what `scene` changes into the buffers. What it damages,
    /// and whether what did not change may look different.
    fn write_scene(
        &mut self,
        scene: &Scene,
        rewritten: &Rewritten,
        [width, height]: [u32; 2],
        depth: bool,
        to: &mut dyn Writes,
    ) -> Result<(Damage, bool)> {
        let resources = &mut self.resources;
        let mut gpu = Gpu {
            device: &resources.device,
            to: &mut *to,
            layouts: &resources.bind_group_layouts,
            max_buffer_size: self.max_instance_data_size,
        };
        let damage = resources
            .instances
            .write(scene, rewritten, &mut gpu)
            .with_context(|| {
                format!(
                    "scene too large: {} paths, {} shadows, {} quads, {} underlines, {} monochrome sprites, {} subpixel sprites, {} polychrome sprites",
                    scene.paths.len(),
                    scene.shadows.len(),
                    scene.quads.len(),
                    scene.underlines.len(),
                    scene.monochrome_sprites.len(),
                    scene.subpixel_sprites.len(),
                    scene.polychrome_sprites.len(),
                )
            })?;
        let globals = GlobalParams {
            viewport_size: [width as f32, height as f32],
            path_paint_base: 0,
            path_curve_base: 0,
            depth_scale: quad_depth_scale(scene.quads.len()),
            quad_count: scene.quads.len() as u32,
            premultiplied_alpha: self.resources().pipelines.premultiplied_alpha() as u32,
            no_depth: !depth as u32,
        };
        Ok((damage, self.write_globals(globals, to)))
    }

    /// mirin: the same draws whichever way the frame is recorded.
    fn draw_scene(&self, scene: &Scene, depth: bool, pass: &mut impl Pass) {
        let instances = &self.resources().instances;

        let depth_scale = quad_depth_scale(scene.quads.len());

        if depth {
            self.draw_instances(
                instances.quads.bind_group(),
                self.resources().pipelines.opaque_quads(),
                instance_range(0..scene.quads.len()),
                pass,
            );
        }

        let mut quad_cursor: u32 = 0;
        let mut path_tile_cursor = 0;
        for batch in scene.batches() {
            // Quad shaders assign each quad its own depth.
            // In every other batch type, the depth is fixed to the position of the quad cursor.
            let (minimum_depth, maximum_depth) = if matches!(&batch, PrimitiveBatch::Quads(_)) {
                (0.0, 1.0)
            } else {
                let depth = quad_depth(quad_cursor, depth_scale);
                (depth, depth)
            };
            pass.set_depth(minimum_depth, maximum_depth);

            match batch {
                PrimitiveBatch::Quads(range) => {
                    quad_cursor += range.len() as u32;
                    self.draw_instances(
                        instances.quads.bind_group(),
                        self.resources().pipelines.quads(),
                        instance_range(range),
                        pass,
                    )
                }
                PrimitiveBatch::Shadows(range) => self.draw_instances(
                    instances.shadows.bind_group(),
                    self.resources().pipelines.shadows(),
                    instance_range(range),
                    pass,
                ),
                PrimitiveBatch::Paths(range) => {
                    let tiles_start = path_tile_cursor;
                    path_tile_cursor += scene.paths[range]
                        .iter()
                        .map(PaintedPath::tile_count)
                        .sum::<usize>();
                    self.draw_instances(
                        instances.paths.bind_group(),
                        self.resources().pipelines.path_tiles(),
                        instance_range(tiles_start..path_tile_cursor),
                        pass,
                    )
                }
                PrimitiveBatch::Underlines(range) => self.draw_instances(
                    instances.underlines.bind_group(),
                    self.resources().pipelines.underlines(),
                    instance_range(range),
                    pass,
                ),
                PrimitiveBatch::MonochromeSprites { texture_id, range } => {
                    self.draw_sprites(
                        instances.monochrome_sprites.bind_group(),
                        texture_id,
                        self.resources().pipelines.mono_sprites(),
                        instance_range(range),
                        pass,
                    );
                }
                PrimitiveBatch::SubpixelSprites { texture_id, range } => {
                    let resources = self.resources();
                    self.draw_sprites(
                        instances.subpixel_sprites.bind_group(),
                        texture_id,
                        resources
                            .pipelines
                            .subpixel_sprites()
                            .unwrap_or_else(|| resources.pipelines.mono_sprites()),
                        instance_range(range),
                        pass,
                    );
                }
                PrimitiveBatch::PolychromeSprites { texture_id, range } => {
                    self.draw_sprites(
                        instances.polychrome_sprites.bind_group(),
                        texture_id,
                        self.resources().pipelines.poly_sprites(),
                        instance_range(range),
                        pass,
                    );
                }
                // Surfaces are macOS-only for video playback and are not
                // implemented by the WGPU renderer.
                PrimitiveBatch::Surfaces(_surfaces) => {}
            }
        }
    }

    fn ensure_depth_texture(&mut self, size: Size<DevicePixels>) {
        let width = size.width.0 as u32;
        let height = size.height.0 as u32;
        if let Some(depth_texture) = &self.depth_texture
            && depth_texture.texture.width() == width
            && depth_texture.texture.height() == height
        {
            return;
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        self.direct.forget_targets();
        let usage = if self.transient_attachments {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT_ATTACHMENT
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        };
        let texture = self
            .resources()
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("depth_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage,
                view_formats: &[],
            });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.depth_texture = Some(DepthTexture { texture, view });
    }

    fn create_texture_bind_group(
        &self,
        label: &str,
        texture_view: &wgpu::TextureView,
    ) -> BindGroup {
        let resources = self.resources();
        BindGroup::new(
            &resources.device,
            &wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &resources.bind_group_layouts.texture,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(texture_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&resources.atlas_sampler),
                    },
                ],
            },
        )
    }

    /// mirin: whether a texture is not the one the last frame drew with
    /// under the same id.
    fn prepare_texture_bind_groups(&mut self, scene: &Scene) -> bool {
        let mut is_other = std::mem::take(&mut self.lacked_texture);
        let mut texture_ids = SmallVec::<[AtlasTextureId; 8]>::new();
        for batch in scene.batches() {
            let texture_id = match batch {
                PrimitiveBatch::MonochromeSprites { texture_id, .. }
                | PrimitiveBatch::SubpixelSprites { texture_id, .. }
                | PrimitiveBatch::PolychromeSprites { texture_id, .. } => texture_id,
                _ => continue,
            };
            if !texture_ids.contains(&texture_id) {
                texture_ids.push(texture_id);
            }
        }

        self.resources_mut()
            .atlas_texture_bind_groups
            .retain(|texture_id, _| texture_ids.contains(texture_id));

        for texture_id in texture_ids {
            let Some(texture_info) = self.atlas.get_texture_info(texture_id) else {
                self.lacked_texture = true;
                is_other |= self
                    .resources_mut()
                    .atlas_texture_bind_groups
                    .remove(&texture_id)
                    .is_some();
                continue;
            };
            let cached = self.resources().atlas_texture_bind_groups.get(&texture_id);
            let cached_generation = cached.map(|cached| cached.texture_generation);
            if cached_generation == Some(texture_info.generation) {
                continue;
            }
            is_other |= cached_generation.is_some();

            let bind_group =
                self.create_texture_bind_group("atlas_texture_bind_group", &texture_info.view);
            self.resources_mut().atlas_texture_bind_groups.insert(
                texture_id,
                CachedTextureBindGroup {
                    texture_generation: texture_info.generation,
                    bind_group,
                },
            );
        }
        is_other
    }

    fn draw_instances(
        &self,
        instances: Option<&BindGroup>,
        pipeline: &Pipeline,
        range: Range<u32>,
        pass: &mut impl Pass,
    ) {
        if let Some(instances) = instances.filter(|_| !range.is_empty()) {
            pass.draw(pipeline, instances, None, range);
        }
    }

    fn draw_sprites(
        &self,
        sprite_instances: Option<&BindGroup>,
        texture_id: AtlasTextureId,
        pipeline: &Pipeline,
        range: Range<u32>,
        pass: &mut impl Pass,
    ) {
        // The atlas has released this texture; the batch belongs to a stale
        // paint that will be replaced once its view re-renders.
        let Some(texture) = self.resources().atlas_texture_bind_groups.get(&texture_id) else {
            return;
        };
        if let Some(instances) = sprite_instances.filter(|_| !range.is_empty()) {
            pass.draw(pipeline, instances, Some(&texture.bind_group), range);
        }
    }
}

impl WgpuRenderer {
    /// Mark the surface as unconfigured so rendering is skipped until a new
    /// surface is provided via [`replace_surface`](Self::replace_surface).
    ///
    /// This does **not** drop the renderer — the device, queue, atlas, and
    /// pipelines stay alive.  Use this when the native window is destroyed
    /// (e.g. Android `TerminateWindow`) but you intend to re-create the
    /// surface later without losing cached atlas textures.
    pub fn unconfigure_surface(&mut self) {
        self.state = match std::mem::replace(&mut self.state, RendererState::Released) {
            RendererState::Ready { mut core, surface } => {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                core.direct.forget_targets();
                drop(surface);
                RendererState::Unconfigured { core }
            }
            state @ (RendererState::Unconfigured { .. } | RendererState::Released) => state,
        };
    }

    /// Replace the wgpu surface with a new one (e.g. after Android destroys
    /// and recreates the native window).  Keeps the device, queue, atlas, and
    /// all pipelines intact so cached `AtlasTextureId`s remain valid.
    ///
    /// The `instance` **must** be the same [`wgpu::Instance`] that was used to
    /// create the adapter and device (i.e. from the [`WgpuContext`]).  Using a
    /// different instance will cause a "Device does not exist" panic because
    /// the wgpu device is bound to its originating instance.
    pub fn replace_surface<W: HasWindowHandle>(
        &mut self,
        window: &W,
        config: WgpuSurfaceConfig,
        instance: &wgpu::Instance,
    ) -> anyhow::Result<()> {
        let window_handle = window
            .window_handle()
            .map_err(|e| anyhow::anyhow!("Failed to get window handle: {e}"))?;

        let surface = create_surface(instance, window_handle.as_raw())?;

        let width = (config.size.width.0 as u32).max(1);
        let height = (config.size.height.0 as u32).max(1);

        let alpha_mode = if config.transparent {
            self.transparent_alpha_mode
        } else {
            self.opaque_alpha_mode
        };
        let alpha_mode_changed = alpha_mode != self.surface_config.alpha_mode;

        self.surface_config.width = width;
        self.surface_config.height = height;
        self.surface_config.alpha_mode = alpha_mode;
        if let Some(mode) = config.preferred_present_mode {
            self.surface_config.present_mode = mode;
        }

        let mut core = match std::mem::replace(&mut self.state, RendererState::Released) {
            RendererState::Ready {
                mut core,
                surface: old_surface,
            } => {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                core.direct.forget_targets();
                drop(old_surface);
                core
            }
            RendererState::Unconfigured { core } => core,
            RendererState::Released => {
                anyhow::bail!("Cannot replace the surface: GPU resources have been released")
            }
        };
        if alpha_mode_changed {
            core.rebuild_pipelines(self.surface_config.format, alpha_mode);
        }
        core.configure(&surface, &self.surface_config);
        self.state = RendererState::Ready { surface, core };

        Ok(())
    }

    pub fn destroy(&mut self) {
        // Release surface-bound GPU resources eagerly so the underlying native
        // window can be destroyed before the renderer itself is dropped.
        self.state = RendererState::Released;
    }

    /// Returns true if the GPU device was lost and recovery is needed.
    pub fn device_lost(&self) -> bool {
        self.device_errors.device_lost()
    }

    /// Returns true if a redraw is needed because GPU state was cleared.
    /// Calling this method clears the flag.
    pub fn needs_redraw(&mut self) -> bool {
        std::mem::take(&mut self.needs_redraw)
    }

    /// Recovers from a lost GPU device by recreating the renderer with a new context.
    ///
    /// Call this after detecting `device_lost()` returns true.
    ///
    /// This method coordinates recovery across multiple windows:
    /// - The first window to call this will recreate the shared context
    /// - Subsequent windows will adopt the already-recovered context
    pub fn recover<W>(&mut self, window: &W) -> anyhow::Result<()>
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync + Clone + 'static,
    {
        let gpu_context = self.context.as_ref().expect("recover requires gpu_context");

        // Check if another window already recovered the context
        let needs_new_context = gpu_context
            .borrow()
            .as_ref()
            .is_none_or(|ctx| ctx.device_lost());

        let window_handle = window
            .window_handle()
            .map_err(|e| anyhow::anyhow!("Failed to get window handle: {e}"))?;

        let config = WgpuSurfaceConfig {
            size: sumi::Size {
                width: sumi::DevicePixels(self.surface_config.width as i32),
                height: sumi::DevicePixels(self.surface_config.height as i32),
            },
            transparent: self.surface_config.alpha_mode != wgpu::CompositeAlphaMode::Opaque,
            preferred_present_mode: Some(self.surface_config.present_mode),
        };

        let surface = if needs_new_context {
            log::warn!("GPU device lost, recreating context...");

            // Drop old resources to release Arc<Device>/Arc<Queue> and GPU resources
            self.state = RendererState::Released;
            *gpu_context.borrow_mut() = None;

            // Wait briefly for the GPU driver to stabilize, then try to
            // recreate the context without software renderers. If this fails
            // the caller should request another frame and retry — the real GPU
            // may need more time to come back (e.g. after suspend/resume).
            std::thread::sleep(std::time::Duration::from_millis(350));

            let (new_context, surface) = create_context_vulkan_first(
                window,
                window_handle.as_raw(),
                &config,
                self.compositor_gpu,
                true,
            )?;
            *gpu_context.borrow_mut() = Some(new_context);
            surface
        } else {
            let ctx_ref = gpu_context.borrow();
            // mirin: as a second window's surface is made (`create_surface_on`).
            create_surface_on(ctx_ref.as_ref().unwrap(), window, window_handle.as_raw())?
        };

        let gpu_context = Rc::clone(gpu_context);
        let ctx_ref = gpu_context.borrow();
        let context = ctx_ref.as_ref().expect("context should exist");

        self.state = RendererState::Released;
        self.atlas.handle_device_lost(context);

        let is_bgr = self.is_bgr;
        *self = Self::new_internal(
            Some(gpu_context.clone()),
            context,
            surface,
            config,
            needs_new_context,
            self.compositor_gpu,
            self.atlas.clone(),
        )?;
        self.set_subpixel_layout(is_bgr);

        log::info!("GPU recovery complete");
        Ok(())
    }
}

#[cfg(any(test, feature = "test-support"))]
struct HeadlessRenderTarget {
    texture: wgpu::Texture,
    // mirin: how wgpu used it last, `None` before it did.
    used: Option<wgpu::TextureUses>,
}

#[cfg(any(test, feature = "test-support"))]
impl HeadlessRenderTarget {
    fn size(&self) -> Size<DevicePixels> {
        Size {
            width: DevicePixels(self.texture.width() as i32),
            height: DevicePixels(self.texture.height() as i32),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub struct WgpuHeadlessRenderer {
    context: WgpuContext,
    core: WgpuRendererCore,
    render_target: Option<HeadlessRenderTarget>,
    observed_error_generation: u64,
    /// mirin: how many frames went round wgpu.
    pub(crate) direct_frames: usize,
}

#[cfg(any(test, feature = "test-support"))]
impl WgpuHeadlessRenderer {
    pub fn new() -> anyhow::Result<Self> {
        let (context, target_format) = WgpuContext::new_headless()?;
        // The device may be shared with earlier renderers; observe only errors raised from
        // here on, including any while this renderer builds its pipelines.
        let observed_error_generation = context.errors().current_generation();
        let atlas = Arc::new(WgpuAtlas::from_context(&context));
        let core = WgpuRendererCore::new(
            &context,
            atlas,
            target_format,
            wgpu::CompositeAlphaMode::Opaque,
        );

        Ok(Self {
            context,
            core,
            render_target: None,
            observed_error_generation,
            direct_frames: 0,
        })
    }

    /// mirin: whether it renders in software (lavapipe), what `cpu`'s
    /// pictures are held to.
    #[cfg(test)]
    pub(crate) fn is_software(&self) -> bool {
        self.context.adapter.get_info().device_type == wgpu::DeviceType::Cpu
    }

    #[cfg(test)]
    pub(crate) fn draws_directly(&self) -> bool {
        self.core.direct.is_on()
    }

    #[cfg(test)]
    pub(crate) fn paint_whole(&mut self) {
        self.core.paints_whole = true;
        self.core.direct.turn_off();
    }

    fn ensure_render_target(&mut self, size: Size<DevicePixels>) -> anyhow::Result<()> {
        anyhow::ensure!(
            size.width.0 > 0 && size.height.0 > 0,
            "invalid headless render target size: {size:?}"
        );
        anyhow::ensure!(
            size.width.0 as u32 <= self.core.max_texture_size
                && size.height.0 as u32 <= self.core.max_texture_size,
            "headless render target size {size:?} exceeds maximum texture dimension {}",
            self.core.max_texture_size
        );
        if self
            .render_target
            .as_ref()
            .is_some_and(|target| target.size() == size)
        {
            return Ok(());
        }

        let texture = self
            .core
            .resources
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("headless_render_target"),
                size: wgpu::Extent3d {
                    width: size.width.0 as u32,
                    height: size.height.0 as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.core.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        self.core.direct.forget_targets();
        let used = None;
        self.render_target = Some(HeadlessRenderTarget { texture, used });
        self.core.images.forget();
        Ok(())
    }

    fn check_gpu_errors(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.context.device_lost(),
            "GPU device was lost during headless rendering"
        );
        if let Some(error) = self
            .context
            .errors()
            .observe_error(&mut self.observed_error_generation)
        {
            anyhow::bail!("GPU error during headless rendering: {error}");
        }
        Ok(())
    }

    fn render(&mut self, scene: &Scene, size: Size<DevicePixels>) -> anyhow::Result<()> {
        self.check_gpu_errors()?;
        self.ensure_render_target(size)?;
        let target = self
            .render_target
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Headless render target was not created"))?;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        {
            if let Some(used) = target.used
                && self.core.draw_into(&target.texture, used, scene)?
            {
                self.direct_frames += 1;
                return Ok(());
            }
            anyhow::ensure!(self.core.direct.leave(None), "the last frame hangs");
        }
        self.core
            .render_frame(scene, &target.texture, wgpu::Color::BLACK)?;
        target.used = Some(wgpu::TextureUses::COLOR_TARGET);
        Ok(())
    }

    /// Copies the current render target back to the CPU. Dimensions come from the
    /// target texture itself, so the copy can never disagree with what was rendered.
    fn read_image(&mut self) -> anyhow::Result<image::RgbaImage> {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        anyhow::ensure!(self.core.direct.leave(None), "the last frame hangs");
        let target = self
            .render_target
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Headless render target was not created"))?;
        target.used = Some(wgpu::TextureUses::COPY_SRC);
        let width = target.texture.width();
        let height = target.texture.height();
        let bytes_per_row = width
            .checked_mul(4)
            .ok_or_else(|| anyhow::anyhow!("Headless render target row size overflowed"))?;
        let padded_bytes_per_row = bytes_per_row
            .checked_next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            .ok_or_else(|| anyhow::anyhow!("Headless padded row size overflowed"))?;
        let buffer_size = u64::from(padded_bytes_per_row)
            .checked_mul(u64::from(height))
            .ok_or_else(|| anyhow::anyhow!("Headless readback buffer size overflowed"))?;
        anyhow::ensure!(
            buffer_size <= self.core.resources.device.limits().max_buffer_size,
            "Headless readback buffer size {buffer_size} exceeds maximum buffer size {}",
            self.core.resources.device.limits().max_buffer_size
        );
        let readback_buffer = self
            .core
            .resources
            .device
            .create_buffer(&wgpu::BufferDescriptor {
                label: Some("headless_readback_buffer"),
                size: buffer_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
        let mut encoder =
            self.core
                .resources
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("headless_readback_encoder"),
                });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = self
            .core
            .resources
            .queue
            .submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        readback_buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                if sender.send(result).is_err() {
                    log::error!("Headless readback receiver was dropped before mapping completed");
                }
            });
        self.core
            .resources
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|error| anyhow::anyhow!("Failed to wait for headless rendering: {error}"))?;
        receiver
            .recv_timeout(std::time::Duration::from_secs(30))
            .map_err(|error| anyhow::anyhow!("Failed to receive headless mapping result: {error}"))?
            .map_err(|error| anyhow::anyhow!("Failed to map headless readback buffer: {error}"))?;
        self.check_gpu_errors()?;

        let mapped_data = readback_buffer.slice(..).get_mapped_range()?;
        let pixel_capacity = usize::try_from(u64::from(bytes_per_row) * u64::from(height))
            .map_err(|_| anyhow::anyhow!("Headless image size exceeds addressable memory"))?;
        let mut pixels = Vec::with_capacity(pixel_capacity);
        for row in mapped_data
            .chunks_exact(padded_bytes_per_row as usize)
            .take(height as usize)
        {
            pixels.extend_from_slice(&row[..bytes_per_row as usize]);
        }
        drop(mapped_data);
        readback_buffer.unmap();

        if self.core.target_format == wgpu::TextureFormat::Bgra8Unorm {
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
        }

        image::RgbaImage::from_raw(width, height, pixels)
            .ok_or_else(|| anyhow::anyhow!("Failed to create image from headless pixel data"))
    }
}

#[cfg(any(test, feature = "test-support"))]
impl sumi::PlatformHeadlessRenderer for WgpuHeadlessRenderer {
    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> anyhow::Result<image::RgbaImage> {
        self.render(scene, size)?;
        self.read_image()
    }

    fn render_scene(&mut self, scene: &Scene, size: Size<DevicePixels>) -> anyhow::Result<()> {
        self.render(scene, size)
    }

    fn sprite_atlas(&self) -> Arc<dyn sumi::PlatformAtlas> {
        self.core.atlas.clone()
    }
}

fn instance_range(range: Range<usize>) -> Range<u32> {
    range.start as u32..range.end as u32
}

fn create_surface(
    instance: &wgpu::Instance,
    raw_window_handle: raw_window_handle::RawWindowHandle,
) -> anyhow::Result<wgpu::Surface<'static>> {
    // Fall back to the display handle already provided via InstanceDescriptor::display.
    create_surface_with_display(instance, None, raw_window_handle)
}

/// mirin: a surface for `window` on the instance of a context that exists
/// already: a host's second window, or a window whose surface is made again.
/// An instance made with a display uses it, as upstream does; a prepared one
/// (`wgpu_prepare.rs`) has none and is given the window's.
fn create_surface_on<W: HasDisplayHandle>(
    context: &WgpuContext,
    window: &W,
    raw_window_handle: raw_window_handle::RawWindowHandle,
) -> anyhow::Result<wgpu::Surface<'static>> {
    let display = if context.instance_lacks_display {
        let display = window
            .display_handle()
            .map_err(|e| anyhow::anyhow!("Failed to get display handle: {e}"))?;
        Some(display.as_raw())
    } else {
        None
    };
    create_surface_with_display(&context.instance, display, raw_window_handle)
}

/// mirin: `create_surface` on an instance made without a display (a prepared
/// one, `wgpu_prepare.rs`), which takes the window's.
fn create_surface_with_display(
    instance: &wgpu::Instance,
    raw_display_handle: Option<raw_window_handle::RawDisplayHandle>,
    raw_window_handle: raw_window_handle::RawWindowHandle,
) -> anyhow::Result<wgpu::Surface<'static>> {
    unsafe {
        instance
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle,
                raw_window_handle,
            })
            .map_err(|e| anyhow::anyhow!("{e}"))
    }
}

/// mirin: the GPU context and the window's surface, on Vulkan alone when it
/// has an adapter that draws to the window, else on Vulkan and GL as
/// upstream asks (`WgpuContext::vulkan_instance` says why).
fn create_context_vulkan_first<W>(
    window: &W,
    raw_window_handle: raw_window_handle::RawWindowHandle,
    config: &WgpuSurfaceConfig,
    compositor_gpu: Option<CompositorGpuHint>,
    reject_software: bool,
) -> anyhow::Result<(WgpuContext, wgpu::Surface<'static>)>
where
    W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync + Clone + 'static,
{
    let started = std::time::Instant::now();
    // mirin: what the platform prepared while it connected (`wgpu_prepare.rs`).
    if !reject_software && let Some(prepared) = WgpuContext::take_prepared_vulkan() {
        log::info!(target: "mirin::startup", "gpu prepared, taken after {:.1}ms", started.elapsed().as_secs_f64() * 1000.0);
        let display = window
            .display_handle()
            .map_err(|e| anyhow::anyhow!("Failed to get display handle: {e}"))?
            .as_raw();
        let create_surface = |instance: &wgpu::Instance| {
            create_surface_with_display(instance, Some(display), raw_window_handle)
                .context("Failed to create surface")
        };
        match WgpuContext::from_prepared_vulkan(prepared, create_surface, config) {
            Ok(created) => {
                log::info!(
                    target: "mirin::startup",
                    "gpu context created in {:.1}ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
                return Ok(created);
            }
            Err(error) => {
                log::info!("The prepared GPU context can't draw to this window: {error:#}")
            }
        }
    }
    let create = |instance: wgpu::Instance| -> anyhow::Result<_> {
        let surface =
            create_surface(&instance, raw_window_handle).context("Failed to create surface")?;
        let context = if reject_software {
            WgpuContext::new_rejecting_software(instance, &surface, config, compositor_gpu)?
        } else {
            WgpuContext::new(instance, &surface, config, compositor_gpu)?
        };
        Ok((context, surface))
    };
    let created =
        create(WgpuContext::vulkan_instance(Some(Box::new(window.clone())))).or_else(|error| {
            log::info!("No Vulkan adapter draws to this window ({error:#}); trying GL as well");
            create(WgpuContext::instance(Some(Box::new(window.clone()))))
        })?;
    log::info!(
        target: "mirin::startup",
        "gpu context created in {:.1}ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    Ok(created)
}

pub(crate) struct RenderingParameters {
    // mirin: for `cpu`
    pub(crate) gamma_ratios: [f32; 4],
    pub(crate) grayscale_enhanced_contrast: f32,
    subpixel_enhanced_contrast: f32,
}

impl RenderingParameters {
    pub(crate) fn new() -> Self {
        use std::env;

        let gamma = env::var("ZED_FONTS_GAMMA")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.8_f32)
            .clamp(1.0, 2.2);
        let gamma_ratios = get_gamma_correction_ratios(gamma);

        let grayscale_enhanced_contrast = env::var("ZED_FONTS_GRAYSCALE_ENHANCED_CONTRAST")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0_f32)
            .max(0.0);

        let subpixel_enhanced_contrast = env::var("ZED_FONTS_SUBPIXEL_ENHANCED_CONTRAST")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.5_f32)
            .max(0.0);

        Self {
            gamma_ratios,
            grayscale_enhanced_contrast,
            subpixel_enhanced_contrast,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi::{
        BorderStyle, ContentMask, Corners, Edges, Hsla, MonochromeSprite, PathCurve, PathPaint,
        PathTile, Point, PolychromeSprite, Quad, Shadow, Size, SubpixelSprite, Underline,
    };
    #[cfg(target_os = "linux")]
    use sumi::{DevicePixels, PlatformHeadlessRenderer, Scene};

    #[cfg(target_os = "linux")]
    fn device_size(width: i32, height: i32) -> Size<DevicePixels> {
        Size {
            width: DevicePixels(width),
            height: DevicePixels(height),
        }
    }

    #[cfg(target_os = "linux")]
    fn solid_quad(x: f32, y: f32, width: f32, height: f32, color: Hsla) -> Quad {
        let bounds = Bounds {
            origin: Point {
                x: x.into(),
                y: y.into(),
            },
            size: Size {
                width: width.into(),
                height: height.into(),
            },
        };
        Quad {
            order: 0,
            border_style: BorderStyle::Solid,
            bounds,
            content_mask: ContentMask { bounds },
            background: color.into(),
            border_color: color,
            corner_radii: Corners::default(),
            border_widths: Edges::default(),
        }
    }

    /// Channels are compared with a small tolerance so the assertions hold across
    /// drivers without pinning exact rasterizer output.
    #[cfg(target_os = "linux")]
    fn assert_pixel(image: &image::RgbaImage, x: u32, y: u32, expected: [u8; 4]) {
        let actual = image.get_pixel(x, y).0;
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| actual.abs_diff(expected) <= 3),
            "pixel ({x}, {y}) was {actual:?}, expected {expected:?}"
        );
    }

    #[cfg(target_os = "linux")]
    const RED: [u8; 4] = [255, 0, 0, 255];
    #[cfg(target_os = "linux")]
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    #[cfg(target_os = "linux")]
    const BLACK: [u8; 4] = [0, 0, 0, 255];

    #[cfg(target_os = "linux")]
    #[test]
    fn headless_renderer_draws_quads_with_distinct_colors() -> anyhow::Result<()> {
        let mut renderer = WgpuHeadlessRenderer::new()?;
        let mut scene = Scene::default();
        scene.insert_primitive(solid_quad(0.0, 0.0, 32.0, 32.0, sumi::red()));
        scene.insert_primitive(solid_quad(32.0, 0.0, 32.0, 32.0, sumi::blue()));
        scene.finish();

        let image = renderer.render_scene_to_image(&scene, device_size(64, 32))?;
        assert_eq!(image.dimensions(), (64, 32));
        assert_pixel(&image, 8, 16, RED);
        assert_pixel(&image, 24, 16, RED);
        assert_pixel(&image, 40, 16, BLUE);
        assert_pixel(&image, 56, 16, BLUE);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn headless_renderer_captures_each_requested_size() -> anyhow::Result<()> {
        let mut renderer = WgpuHeadlessRenderer::new()?;
        let mut scene = Scene::default();
        scene.insert_primitive(solid_quad(2.0, 2.0, 4.0, 3.0, sumi::red()));
        scene.finish();

        // 13 px rows are 52 bytes, forcing readback to strip copy-row padding.
        let image = renderer.render_scene_to_image(&scene, device_size(13, 7))?;
        assert_eq!(image.dimensions(), (13, 7));
        assert_pixel(&image, 0, 0, BLACK);
        assert_pixel(&image, 3, 3, RED);
        assert_pixel(&image, 12, 6, BLACK);

        let image = renderer.render_scene_to_image(&scene, device_size(17, 9))?;
        assert_eq!(image.dimensions(), (17, 9));
        assert_pixel(&image, 3, 3, RED);
        assert_pixel(&image, 16, 8, BLACK);

        let image = renderer.render_scene_to_image(&Scene::default(), device_size(13, 7))?;
        assert_eq!(image.dimensions(), (13, 7));
        assert!(image.pixels().all(|pixel| pixel.0 == BLACK));
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn headless_renderer_reuses_target_for_same_size() -> anyhow::Result<()> {
        let mut renderer = WgpuHeadlessRenderer::new()?;
        let target_texture = |renderer: &WgpuHeadlessRenderer| {
            renderer
                .render_target
                .as_ref()
                .map(|target| target.texture.clone())
        };

        renderer.render_scene(&Scene::default(), device_size(16, 16))?;
        let first = target_texture(&renderer);
        assert!(first.is_some());

        renderer.render_scene(&Scene::default(), device_size(16, 16))?;
        assert_eq!(target_texture(&renderer), first);

        renderer.render_scene(&Scene::default(), device_size(16, 17))?;
        assert_ne!(target_texture(&renderer), first);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn headless_renderer_rejects_invalid_sizes() -> anyhow::Result<()> {
        let mut renderer = WgpuHeadlessRenderer::new()?;
        let too_large = renderer.core.max_texture_size as i32 + 1;

        for size in [
            device_size(0, 8),
            device_size(8, 0),
            device_size(-1, 8),
            device_size(too_large, 8),
        ] {
            assert!(
                renderer.render_scene(&Scene::default(), size).is_err(),
                "{size:?} should be rejected"
            );
            assert!(
                renderer
                    .render_scene_to_image(&Scene::default(), size)
                    .is_err(),
                "{size:?} should be rejected"
            );
        }

        // Rejection must leave the renderer usable.
        let image = renderer.render_scene_to_image(&Scene::default(), device_size(4, 4))?;
        assert_eq!(image.dimensions(), (4, 4));
        Ok(())
    }

    #[test]
    fn storage_buffer_shader_is_valid_wgsl() {
        validate_wgsl(STORAGE_BUFFER_SHADERS, naga::valid::Capabilities::empty());
    }

    #[test]
    fn subpixel_shader_is_valid_wgsl() {
        validate_wgsl(
            SUBPIXEL_SHADERS,
            naga::valid::Capabilities::DUAL_SOURCE_BLENDING,
        );
    }

    fn validate_wgsl(source: &str, capabilities: naga::valid::Capabilities) {
        let module = naga::front::wgsl::parse_str(source).expect("shader should parse");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
            .validate(&module)
            .expect("shader should validate");
    }

    #[test]
    fn record_sizes_match_shader_word_strides() {
        assert_eq!(std::mem::size_of::<Quad>(), 40 * 4);
        assert_eq!(std::mem::size_of::<Shadow>(), 32 * 4);
        assert_eq!(std::mem::size_of::<PathTile>(), 14 * 4);
        assert_eq!(std::mem::size_of::<PathCurve>(), 10 * 4);
        assert_eq!(std::mem::size_of::<PathPaint>(), 28 * 4);
        assert_eq!(std::mem::size_of::<Underline>(), 16 * 4);
        assert_eq!(std::mem::size_of::<MonochromeSprite>(), 28 * 4);
        assert_eq!(std::mem::size_of::<SubpixelSprite>(), 28 * 4);
        assert_eq!(std::mem::size_of::<PolychromeSprite>(), 24 * 4);
    }
}
