//! mirin: what the renderer draws with, each with its raw Vulkan handle
//! where there is one, for the frames that go round wgpu (`wgpu_direct.rs`);
//! and the two ways a frame is written and drawn, behind one face.

use std::ops::Range;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod handles {
    use ash::vk;
    use wgpu::hal::vulkan::take_made;

    pub(crate) type RawBuffer = vk::Buffer;
    pub(crate) type RawBindGroup = vk::DescriptorSet;
    #[derive(Clone, Copy, Debug)]
    pub(crate) struct RawPipeline {
        pub(crate) pipeline: vk::Pipeline,
        pub(crate) layout: vk::PipelineLayout,
    }

    pub(super) fn buffer(buffer: &wgpu::Buffer) -> Option<RawBuffer> {
        // SAFETY: the handle is not destroyed through it.
        let buffer = unsafe { buffer.as_hal::<wgpu::hal::api::Vulkan>() }?;
        Some(unsafe { buffer.raw_handle() })
    }

    pub(super) fn bind_group(make: impl FnOnce() -> wgpu::BindGroup) -> super::BindGroup {
        take_made();
        let wgpu = make();
        let raw = take_made().bind_group;
        super::BindGroup { wgpu, raw }
    }

    pub(super) fn pipeline(make: impl FnOnce() -> wgpu::RenderPipeline) -> super::Pipeline {
        take_made();
        let wgpu = make();
        let made = take_made();
        let raw = made.pipeline.zip(made.pipeline_layout);
        let raw = raw.map(|(pipeline, layout)| RawPipeline { pipeline, layout });
        super::Pipeline { wgpu, raw }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
mod handles {
    pub(crate) type RawBuffer = std::convert::Infallible;
    pub(crate) type RawBindGroup = std::convert::Infallible;
    pub(crate) type RawPipeline = std::convert::Infallible;

    pub(super) fn buffer(_buffer: &wgpu::Buffer) -> Option<RawBuffer> {
        None
    }

    pub(super) fn bind_group(make: impl FnOnce() -> wgpu::BindGroup) -> super::BindGroup {
        let (wgpu, raw) = (make(), None);
        super::BindGroup { wgpu, raw }
    }

    pub(super) fn pipeline(make: impl FnOnce() -> wgpu::RenderPipeline) -> super::Pipeline {
        let (wgpu, raw) = (make(), None);
        super::Pipeline { wgpu, raw }
    }
}

pub(crate) use handles::{RawBindGroup, RawBuffer, RawPipeline};

#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) struct Buffer {
    pub(crate) wgpu: wgpu::Buffer,
    pub(crate) raw: Option<RawBuffer>,
}

impl Buffer {
    pub(crate) fn new(device: &wgpu::Device, about: &wgpu::BufferDescriptor) -> Self {
        let wgpu = device.create_buffer(about);
        let raw = handles::buffer(&wgpu);
        Self { wgpu, raw }
    }

    pub(crate) fn holds(&self, bytes: usize) -> bool {
        self.wgpu.size() >= bytes as u64
    }
}

pub(crate) struct BindGroup {
    pub(crate) wgpu: wgpu::BindGroup,
    #[allow(dead_code)]
    pub(crate) raw: Option<RawBindGroup>,
}

impl BindGroup {
    pub(crate) fn new(device: &wgpu::Device, about: &wgpu::BindGroupDescriptor) -> Self {
        handles::bind_group(|| device.create_bind_group(about))
    }
}

pub(crate) struct Pipeline {
    pub(crate) wgpu: wgpu::RenderPipeline,
    #[allow(dead_code)]
    pub(crate) raw: Option<RawPipeline>,
}

impl Pipeline {
    /// `make` makes the pipeline's layout, and then the pipeline.
    pub(crate) fn new(make: impl FnOnce() -> wgpu::RenderPipeline) -> Self {
        handles::pipeline(make)
    }
}

/// Where a frame writes what its buffers hold.
pub(crate) trait Writes {
    fn write(&mut self, buffer: &Buffer, offset: u64, bytes: &[u8]);
}

impl Writes for &wgpu::Queue {
    fn write(&mut self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        self.write_buffer(&buffer.wgpu, offset, bytes);
    }
}

/// Where a frame's batches are drawn, with the globals already bound.
pub(crate) trait Pass {
    /// The depth that what is drawn from here on is held within.
    fn set_depth(&mut self, least: f32, most: f32);
    fn draw(
        &mut self,
        pipeline: &Pipeline,
        instances: &BindGroup,
        texture: Option<&BindGroup>,
        range: Range<u32>,
    );
}

pub(crate) struct WgpuPass<'a> {
    pub(crate) pass: wgpu::RenderPass<'a>,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Pass for WgpuPass<'_> {
    fn set_depth(&mut self, least: f32, most: f32) {
        let (width, height) = (self.width, self.height);
        self.pass.set_viewport(0.0, 0.0, width, height, least, most);
    }

    fn draw(
        &mut self,
        pipeline: &Pipeline,
        instances: &BindGroup,
        texture: Option<&BindGroup>,
        range: Range<u32>,
    ) {
        if let Some(texture) = texture {
            self.pass.set_bind_group(2, &texture.wgpu, &[]);
        }
        self.pass.set_pipeline(&pipeline.wgpu);
        self.pass.set_bind_group(1, &instances.wgpu, &[]);
        self.pass.draw(0..4, range);
    }
}
