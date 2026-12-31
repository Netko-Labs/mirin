//! mirin: frames that need nothing new go round wgpu.
//!
//! Most frames change a few primitives: no texture, buffer, pipeline or bind
//! group is made for them, nothing is uploaded to the atlas and no embed's
//! buffer is shown. wgpu then
//! spends several times what the driver does on tracking and a second
//! submission. Such a frame is written and drawn as any other
//! (`write_scene`, `draw_scene`) but recorded into the fork's `DirectFrames`,
//! with the raw handles of what wgpu made (`wgpu_raw.rs`). Any other frame,
//! and every frame where the device can't, goes through wgpu.
//!
//! The two ways are never in flight at once: `enter` waits for wgpu's
//! submissions and `leave` for these. So what wgpu frees is not in use, and
//! each finds the resources in the state it left them in.

// conventions: >300 lines — when a frame may go this way, and how it does; split when next touched

use super::WgpuRendererCore;
use crate::wgpu_atlas::Rewritten;
use crate::wgpu_damage::{Area, Damage};
use anyhow::{Context as _, Result};
use ash::vk::{self, Handle as _};
use recorder::Recorder;
use smallvec::SmallVec;
use std::time::Duration;
use sumi::{AtlasTextureId, PrimitiveBatch, Scene};
use wgpu::hal::vulkan::{
    DirectDepth, DirectFrames, DirectPass, KeptImage, SurfaceTexture, Texture,
};
use wgpu::hal::{Queue as _, Surface as _, SurfaceError, api::Vulkan};

#[path = "wgpu_direct/recorder.rs"]
mod recorder;

/// As wgpu-core waits for an image.
const PATIENCE: Duration = Duration::from_secs(1);

pub(super) struct Direct {
    frames: Option<DirectFrames>,
    /// Whether the last frame was one of these.
    in_turn: bool,
}

impl Direct {
    /// `MIRIN_METAL_DIRECT=0` draws every frame through wgpu, to tell what
    /// this path gets wrong from the rest.
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let is_wanted = std::env::var("MIRIN_METAL_DIRECT").map_or(true, |value| value != "0");
        // SAFETY: the device is not destroyed through it.
        let device = unsafe { device.as_hal::<Vulkan>() }.filter(|_| is_wanted);
        let frames = device.map(|device| DirectFrames::new(&device));
        let frames = frames.and_then(|frames| {
            frames.unwrap_or_else(|error| {
                log::warn!("Frames go through wgpu: {error}");
                None
            })
        });
        Self {
            frames,
            in_turn: false,
        }
    }

    #[cfg(test)]
    pub(super) fn is_on(&self) -> bool {
        self.frames.is_some()
    }

    #[cfg(test)]
    pub(super) fn turn_off(&mut self) {
        self.frames = None;
    }

    /// Whether the next frame can be one of these: wgpu's are done.
    fn enter(&mut self, device: &wgpu::Device, surface: Option<&wgpu::Surface<'_>>) -> bool {
        if self.in_turn {
            return true;
        }
        let everything = wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(PATIENCE),
        };
        self.in_turn = device.poll(everything).is_ok();
        if self.in_turn {
            forget_submissions(surface);
        }
        self.in_turn
    }

    /// Whether wgpu can draw the next frame: these are done.
    pub(super) fn leave(&mut self, surface: Option<&wgpu::Surface<'_>>) -> bool {
        if let Some(frames) = self.frames.as_mut().filter(|_| self.in_turn) {
            match frames.finish(PATIENCE) {
                Ok(true) => {}
                Ok(false) => return false,
                Err(error) => {
                    log::error!("Waiting for a frame: {error}");
                    self.frames = None;
                }
            }
            forget_submissions(surface);
        }
        self.in_turn = false;
        true
    }

    /// The images drawn into are about to go.
    pub(super) fn forget_targets(&mut self) {
        let Some(frames) = &mut self.frames else {
            return;
        };
        match frames.finish(PATIENCE) {
            // SAFETY: just finished.
            Ok(true) => unsafe { frames.forget_targets() },
            // Dropping them waits longer, and then has no targets either.
            Ok(false) | Err(_) => self.frames = None,
        }
    }
}

/// Every submission that used `surface`'s images is done.
fn forget_submissions(surface: Option<&wgpu::Surface<'_>>) {
    // SAFETY: the callers just waited for all of them.
    unsafe {
        let surface = surface.and_then(|surface| surface.as_hal::<Vulkan>());
        if let Some(surface) = surface {
            surface.forget_submissions();
        }
    }
}

/// What a frame is drawn into.
struct Target {
    image: vk::Image,
    format: wgpu::TextureFormat,
    size: [u32; 2],
    /// The layout it is in when it holds an earlier frame, and is left in.
    layout: vk::ImageLayout,
    clear: [f32; 4],
}

impl WgpuRendererCore {
    /// Draw and present `scene` without wgpu: whether that worked, or `None`
    /// when this frame has to go through wgpu.
    pub(super) fn draw_directly(
        &mut self,
        surface: &wgpu::Surface<'_>,
        config: &wgpu::SurfaceConfiguration,
        scene: &Scene,
    ) -> Option<bool> {
        let size = [config.width, config.height];
        if !self.is_settled(scene, size)
            || !self.direct.enter(&self.resources.device, Some(surface))
        {
            return None;
        }
        match self.present_directly(surface, config, scene) {
            Ok(is_drawn) => Some(is_drawn),
            Err(error) => {
                // wgpu's own way reports a lost device, and recovers from it.
                log::error!("A frame without wgpu failed, the next go through it: {error:#}");
                self.direct.frames = None;
                self.direct.in_turn = false;
                self.resources.instances = Default::default();
                self.globals = None;
                self.configure(surface, config);
                Some(false)
            }
        }
    }

    fn present_directly(
        &mut self,
        surface: &wgpu::Surface<'_>,
        config: &wgpu::SurfaceConfiguration,
        scene: &Scene,
    ) -> Result<bool> {
        // SAFETY: neither is destroyed through these.
        let raw_surface = unsafe { surface.as_hal::<Vulkan>() }.context("no Vulkan surface")?;
        let queue = self.resources.queue.clone();
        let queue = unsafe { queue.as_hal::<Vulkan>() }.context("no Vulkan queue")?;
        let frames = self.direct.frames.as_mut().context("no direct frames")?;
        if !frames.ready(PATIENCE)? {
            return Ok(false);
        }
        if frames.is_idle() {
            // SAFETY: just asked, which spares `acquire_texture` a wait.
            unsafe { raw_surface.forget_submissions() };
        }
        // SAFETY: the surface is configured, and no image of it is acquired.
        let acquired = match unsafe { raw_surface.acquire_texture(Some(PATIENCE), frames.fence()) }
        {
            Ok(acquired) if !acquired.suboptimal => acquired.texture,
            Ok(_) | Err(SurfaceError::Outdated | SurfaceError::Lost | SurfaceError::Other(_)) => {
                drop(raw_surface);
                self.configure(surface, config);
                return Ok(false);
            }
            Err(SurfaceError::Timeout | SurfaceError::Occluded) => return Ok(false),
            Err(SurfaceError::Device(error)) => return Err(error.into()),
        };
        let image: &Texture = std::borrow::Borrow::borrow(&acquired);
        let target = Target {
            // SAFETY: the image is not destroyed through it.
            image: unsafe { image.raw_handle() },
            format: config.format,
            size: [config.width, config.height],
            layout: vk::ImageLayout::PRESENT_SRC_KHR,
            clear: [0.0; 4],
        };
        let kept = self.record_directly(scene, &target, &queue, Some(&acquired))?;
        // SAFETY: the image was presented before if `kept` says so. The
        // frame drawn into it was just submitted.
        let presented = unsafe {
            image.keep(kept);
            queue.present(&raw_surface, acquired)
        };
        match presented {
            Err(SurfaceError::Device(error)) => Err(error.into()),
            // The next acquire says what is wrong with the surface.
            _ => Ok(true),
        }
    }

    /// Draw `scene` into a texture wgpu used last as `used`, without wgpu:
    /// `false` when this frame has to go through it.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn draw_into(
        &mut self,
        texture: &wgpu::Texture,
        used: wgpu::TextureUses,
        scene: &Scene,
    ) -> Result<bool> {
        let size = [texture.width(), texture.height()];
        if !self.is_settled(scene, size) || !self.direct.enter(&self.resources.device, None) {
            return Ok(false);
        }
        let frames = self.direct.frames.as_mut().context("no direct frames")?;
        anyhow::ensure!(frames.ready(PATIENCE)?, "the GPU hangs");
        let queue = self.resources.queue.clone();
        // SAFETY: neither is destroyed through these.
        let queue = unsafe { queue.as_hal::<Vulkan>() }.context("no Vulkan queue")?;
        let image =
            unsafe { texture.as_hal::<Vulkan>() }.map(|image| unsafe { image.raw_handle() });
        let image = image.context("no Vulkan image")?;
        let target = Target {
            image,
            format: texture.format(),
            size,
            layout: wgpu::hal::vulkan::conv::derive_image_layout(used, texture.format()),
            clear: [0.0, 0.0, 0.0, 1.0],
        };
        self.record_directly(scene, &target, &queue, None)?;
        Ok(true)
    }

    /// Whether everything `scene` draws with exists, is in the state its last
    /// wgpu frame left it in, and nothing has to go.
    fn is_settled(&mut self, scene: &Scene, [width, height]: [u32; 2]) -> bool {
        if self.direct.frames.is_none()
            || self.lacked_texture
            || !self.atlas.is_still()
            || width.max(height) > self.max_texture_size
            || !self.resources.instances.fit(scene)
        {
            return false;
        }
        if self.depth(scene) {
            let depth = self.depth_texture.as_ref().map(|depth| &depth.texture);
            if !depth.is_some_and(|depth| depth.width() == width && depth.height() == height) {
                return false;
            }
        }
        let known = &self.resources.atlas_texture_bind_groups;
        let mut drawn = SmallVec::<[AtlasTextureId; 8]>::new();
        for batch in scene.batches() {
            let texture_id = match batch {
                PrimitiveBatch::MonochromeSprites { texture_id, .. }
                | PrimitiveBatch::SubpixelSprites { texture_id, .. }
                | PrimitiveBatch::PolychromeSprites { texture_id, .. } => texture_id,
                _ => continue,
            };
            if drawn.contains(&texture_id) {
                continue;
            }
            drawn.push(texture_id);
            let generation = known.get(&texture_id).map(|known| known.texture_generation);
            if generation.is_none() || generation != self.atlas.generation(texture_id) {
                return false;
            }
        }
        drawn.len() == known.len()
    }

    /// Write, draw and submit `scene`. What of the image was kept, if any.
    fn record_directly(
        &mut self,
        scene: &Scene,
        target: &Target,
        queue: &wgpu::hal::vulkan::Queue,
        acquired: Option<&SurfaceTexture>,
    ) -> Result<Option<KeptImage>> {
        let frames = self.direct.frames.take().context("no direct frames")?;
        let mut recorder = Recorder::new(frames, target.size);
        let kept = self.record_with(&mut recorder, scene, target, queue, acquired);
        self.direct.frames = Some(recorder.frames);
        kept
    }

    fn record_with(
        &mut self,
        recorder: &mut Recorder,
        scene: &Scene,
        target: &Target,
        queue: &wgpu::hal::vulkan::Queue,
        acquired: Option<&SurfaceTexture>,
    ) -> Result<Option<KeptImage>> {
        let [width, height] = target.size;
        recorder.frames.begin()?;
        let depth = self.depth(scene);
        let (mut damage, looks_other) =
            self.write_scene(scene, &Rewritten::default(), target.size, depth, recorder)?;
        if looks_other {
            damage = Damage::Whole;
        }
        let kept = self.kept_image(target.image.as_raw(), damage, width, height);
        let depth_view = self.depth_texture.as_ref().filter(|_| depth);
        // SAFETY: the view is not destroyed through it.
        let depth_view = depth_view.and_then(|depth| unsafe { depth.view.as_hal::<Vulkan>() });
        let depth_view = depth_view.map(|view| DirectDepth::of(&view));
        anyhow::ensure!(depth_view.is_some() == depth, "no depth view");
        let everything = Area {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        let pass = DirectPass {
            image: target.image,
            format: target.format,
            extent: vk::Extent2D { width, height },
            depth: depth_view,
            before: match kept {
                Some(_) => target.layout,
                None => vk::ImageLayout::UNDEFINED,
            },
            after: target.layout,
            area: rect(kept.map_or(everything, |(_, repaint)| repaint)),
            clear: target.clear,
        };
        // SAFETY: `images` knows only images painted since the surface was
        // configured, which are in `target.layout`; the scissor is the area;
        // `configure` forgets the targets. The resources are as wgpu's last
        // frame left them (`is_settled`), and it is done with them (`enter`).
        unsafe {
            recorder.frames.begin_pass(&pass)?;
            recorder.bind_globals(&self.resources.globals_bind_group, self.any_layout()?);
            self.draw_scene(scene, depth, recorder);
            recorder.frames.end_pass(&pass)?;
            anyhow::ensure!(!recorder.lacks_handle, "something has no Vulkan handle");
            recorder.frames.submit(queue, acquired)?;
        }
        Ok(kept.map(|(kept, _)| kept))
    }

    /// A pipeline layout: all of them begin with the globals.
    fn any_layout(&self) -> Result<vk::PipelineLayout> {
        let raw = self.resources.pipelines.quads().raw;
        Ok(raw.context("the pipeline has no Vulkan handle")?.layout)
    }

    /// What of `image`, by handle, to paint for a frame that changes
    /// `damage`, and what of it differs; `None` for all of it.
    pub(super) fn kept_image(
        &mut self,
        image: u64,
        damage: Damage,
        width: u32,
        height: u32,
    ) -> Option<(KeptImage, Area)> {
        let repaint = self.images.take(image, damage).within(width, height);
        let (repaint, changed) = repaint.zip(damage.within(width, height))?;
        let kept = KeptImage {
            repaint: rect(repaint),
            changed: rect(changed),
        };
        (!self.paints_whole).then_some((kept, repaint))
    }
}

fn rect(area: Area) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D {
            x: area.left as i32,
            y: area.top as i32,
        },
        extent: vk::Extent2D {
            width: area.right - area.left,
            height: area.bottom - area.top,
        },
    }
}
