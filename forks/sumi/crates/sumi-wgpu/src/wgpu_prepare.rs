//! mirin: the GPU context started while the app starts, not when its first
//! window opens.
//!
//! Upstream makes the GPU context when the first window's renderer is
//! created: the Vulkan instance (loading the loader, the driver and, for
//! radv, LLVM: 12–15 ms), the adapters (~5 ms) and a device (~4 ms), one
//! after the other on the main thread, after the platform has connected and
//! the app has built its window. The platform now asks for them as it
//! connects (`WgpuContext::prepare_vulkan`), on a background thread; the
//! first window takes what is ready (waiting for the rest), makes its
//! surface on that instance and tests the device with it, as upstream's
//! adapter selection does. When the prepared device can't draw to the window
//! (or nothing was prepared), the window makes its context as upstream does.

use crate::wgpu_pipelines::ParsedShaders;
use crate::{CompositorGpuHint, WgpuContext, WgpuRenderer, WgpuSurfaceConfig};
use std::cell::RefCell;
use sumi_util::ResultExt as _;

/// A Vulkan instance, its hardware adapters in upstream's order of
/// preference, and a device made on the first of them.
pub(crate) struct PreparedVulkan {
    instance: wgpu::Instance,
    adapters: Vec<wgpu::Adapter>,
    first_device: Option<(wgpu::Device, wgpu::Queue, bool, wgpu::TextureFormat)>,
    /// The shaders, being parsed for `first_device` on another background
    /// thread (~4.5 ms the first frame spent otherwise).
    shaders: Option<sumi::Task<ParsedShaders>>,
}

/// Whether this process asked for subpixel text (`MIRIN_METAL_TEXT=subpixel`,
/// which mirin-metal's host reads the same way; anything else is grays on
/// Linux). The window's own pipelines do not ask: a subpixel pipeline parses
/// its shaders when it is first made, if they were not parsed ahead.
fn subpixel_text_asked() -> bool {
    asks_for_subpixel(std::env::var("MIRIN_METAL_TEXT").ok().as_deref())
}

fn asks_for_subpixel(text: Option<&str>) -> bool {
    text.map(str::trim) == Some("subpixel")
}

/// Whether a hardware Vulkan device can be found. `prepare` keeps hardware
/// adapters only, so with software Vulkan alone it readies nothing, while
/// loading the drivers maps lavapipe's LLVM, which never unloads (NODELETE):
/// 2.2 MB of relocated data each host would hold for good, window or not.
fn hardware_vulkan_possible() -> bool {
    let driver_files = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"]
        .iter()
        .find_map(|name| std::env::var(name).ok());
    let select = std::env::var("VK_LOADER_DRIVERS_SELECT").ok();
    let (render_nodes, nvidia) = gpu_device_nodes();
    can_have_hardware(
        driver_files.as_deref(),
        select.as_deref(),
        render_nodes,
        nvidia,
    )
}

#[cfg(target_os = "linux")]
fn gpu_device_nodes() -> (bool, bool) {
    let render_nodes = std::fs::read_dir("/dev/dri").is_ok_and(|nodes| {
        nodes
            .flatten()
            .any(|node| node.file_name().to_string_lossy().starts_with("renderD"))
    });
    (
        render_nodes,
        std::path::Path::new("/dev/nvidiactl").exists(),
    )
}

#[cfg(not(target_os = "linux"))]
fn gpu_device_nodes() -> (bool, bool) {
    (true, false)
}

fn can_have_hardware(
    driver_files: Option<&str>,
    select: Option<&str>,
    render_nodes: bool,
    nvidia: bool,
) -> bool {
    let only_lavapipe = |list: &str, separator: char| {
        let entries: Vec<&str> = list
            .split(separator)
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .collect();
        !entries.is_empty()
            && entries.iter().all(|entry| {
                entry
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.contains("lvp"))
            })
    };
    if driver_files.is_some_and(|files| only_lavapipe(files, ':'))
        || select.is_some_and(|filter| only_lavapipe(filter, ','))
    {
        return false;
    }
    render_nodes || nvidia
}

thread_local! {
    /// The work `prepare_vulkan` started, until a window takes it.
    static PREPARED: RefCell<Option<sumi::Task<Option<PreparedVulkan>>>> =
        const { RefCell::new(None) };
}

impl WgpuContext {
    /// Start making the Vulkan instance, the adapters and a device on
    /// `executor`, for the first window's renderer to take; `compositor_gpu`
    /// (run there too) names the GPU to prefer. Call on the thread that
    /// creates windows.
    pub fn prepare_vulkan(
        executor: &sumi::BackgroundExecutor,
        compositor_gpu: impl FnOnce() -> Option<CompositorGpuHint> + Send + 'static,
    ) {
        if !hardware_vulkan_possible() {
            log::info!(target: "mirin::startup", "gpu not prepared: software Vulkan only");
            return;
        }
        let shaders_executor = executor.clone();
        let task = executor.spawn(async move { prepare(compositor_gpu(), shaders_executor).await });
        PREPARED.with(|slot| *slot.borrow_mut() = Some(task));
    }

    /// What `prepare_vulkan` made, once it is done; None if nothing was
    /// started, it was taken already, or no hardware adapter was found.
    pub(crate) fn take_prepared_vulkan() -> Option<PreparedVulkan> {
        let task = PREPARED.with(|slot| slot.borrow_mut().take())?;
        sumi::block_on(task)
    }

    /// The context on what was prepared, and the window's surface made on
    /// its instance by `create_surface`: the first adapter that can draw to
    /// the surface, tested by configuring it, as upstream selects one.
    pub(crate) fn from_prepared_vulkan(
        prepared: PreparedVulkan,
        create_surface: impl FnOnce(&wgpu::Instance) -> anyhow::Result<wgpu::Surface<'static>>,
        config: &WgpuSurfaceConfig,
    ) -> anyhow::Result<(Self, wgpu::Surface<'static>)> {
        let PreparedVulkan {
            instance,
            adapters,
            mut first_device,
            mut shaders,
        } = prepared;
        let surface = create_surface(&instance)?;
        for (index, adapter) in adapters.into_iter().enumerate() {
            let info = adapter.get_info();
            let prepared_device = if index == 0 {
                first_device.take()
            } else {
                None
            };
            let prepared_shaders = if prepared_device.is_some() {
                shaders.take()
            } else {
                None
            };
            let tested = sumi::block_on(async {
                match prepared_device {
                    Some(device) => test_device(&adapter, device, &surface, config).await,
                    None => Self::try_adapter_with_surface(&adapter, &surface, config).await,
                }
            });
            match tested {
                Ok((device, queue, dual_source_blending, color_texture_format)) => {
                    let mut context = Self::from_native_adapter_and_device(
                        instance,
                        adapter,
                        device,
                        queue,
                        dual_source_blending,
                        color_texture_format,
                    );
                    // `prepare` made the instance before the platform had
                    // connected, so it holds no display: the surfaces of
                    // this context's later windows bring their own.
                    context.instance_lacks_display = true;
                    if let Some(shaders) = prepared_shaders {
                        context.pipeline_cache().seed_shaders(shaders);
                    }
                    return Ok((context, surface));
                }
                Err(error) => log::info!(
                    "Adapter {} ({:?}) failed: {error:#}, trying next...",
                    info.name,
                    info.backend
                ),
            }
        }
        anyhow::bail!("No prepared GPU adapter can configure the display surface")
    }
}

async fn prepare(
    compositor_gpu: Option<CompositorGpuHint>,
    executor: sumi::BackgroundExecutor,
) -> Option<PreparedVulkan> {
    let started = std::time::Instant::now();
    let instance = WgpuContext::vulkan_instance(None);
    let mut adapters = instance.enumerate_adapters(wgpu::Backends::all()).await;
    // Software adapters are left to upstream's way, which tries GL too.
    adapters.retain(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu);
    WgpuContext::sort_adapters(
        &mut adapters,
        WgpuContext::device_id_filter(),
        compositor_gpu.as_ref(),
    );
    let first = adapters.first()?;
    let first_device = WgpuContext::create_device(first).await.log_err();
    let shaders = first_device
        .as_ref()
        .map(|(device, _, dual_source_blending, _)| {
            let device = device.clone();
            // The subpixel shaders only for a process that asked for
            // subpixel text: one that draws in grays never uses them, and
            // their module is 1 MB it would hold for as long as it lives.
            let dual_source_blending = *dual_source_blending && subpixel_text_asked();
            executor.spawn(async move { ParsedShaders::parse(&device, dual_source_blending) })
        });
    log::info!(
        target: "mirin::startup",
        "gpu prepared in {:.1}ms ({} adapter(s))",
        started.elapsed().as_secs_f64() * 1000.0,
        adapters.len()
    );
    Some(PreparedVulkan {
        instance,
        adapters,
        first_device,
        shaders,
    })
}

/// Upstream's `try_adapter_with_surface` for a device made already.
async fn test_device(
    adapter: &wgpu::Adapter,
    (device, queue, dual_source_blending, color_texture_format): (
        wgpu::Device,
        wgpu::Queue,
        bool,
        wgpu::TextureFormat,
    ),
    surface: &wgpu::Surface<'_>,
    config: &WgpuSurfaceConfig,
) -> anyhow::Result<(wgpu::Device, wgpu::Queue, bool, wgpu::TextureFormat)> {
    let caps = surface.get_capabilities(adapter);
    if caps.formats.is_empty() {
        anyhow::bail!("no compatible surface formats");
    }
    if caps.alpha_modes.is_empty() {
        anyhow::bail!("no compatible alpha modes");
    }
    let (surface_config, _, _) =
        WgpuRenderer::surface_configuration(surface, adapter, &device, config)?;
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    surface.configure(&device, &surface_config);
    if let Some(error) = error_scope.pop().await {
        anyhow::bail!("surface configuration failed: {error}");
    }
    Ok((device, queue, dual_source_blending, color_texture_format))
}

#[cfg(test)]
mod tests {
    use super::{asks_for_subpixel, can_have_hardware};

    #[test]
    fn software_vulkan_alone_prepares_nothing() {
        let lvp = Some("/usr/share/vulkan/icd.d/lvp_icd.x86_64.json");
        assert!(!can_have_hardware(lvp, None, true, true));
        assert!(!can_have_hardware(None, Some("*lvp*"), true, false));
        assert!(!can_have_hardware(None, None, false, false));
        let both = Some("/a/lvp_icd.json:/a/radeon_icd.json");
        assert!(can_have_hardware(both, None, true, false));
        assert!(can_have_hardware(None, Some("*radeon*"), true, false));
        assert!(can_have_hardware(Some(""), None, true, false));
        assert!(can_have_hardware(None, None, false, true));
    }

    #[test]
    fn the_subpixel_shaders_are_parsed_ahead_only_when_subpixel_text_is_asked() {
        assert!(asks_for_subpixel(Some("subpixel")));
        assert!(asks_for_subpixel(Some(" subpixel\n")));
        for other in [None, Some(""), Some("grayscale"), Some("lcd")] {
            assert!(!asks_for_subpixel(other));
        }
    }
}
