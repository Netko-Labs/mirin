//! A frame being recorded: `Writes` and `Pass` on raw handles, each state
//! set only when it differs from what is set.

use crate::wgpu_raw::{BindGroup, Buffer, Pass, Pipeline, Writes};
use ash::vk;
use std::ops::Range;
use wgpu::hal::vulkan::DirectFrames;

const GRAPHICS: vk::PipelineBindPoint = vk::PipelineBindPoint::GRAPHICS;

pub(super) struct Recorder {
    pub(super) frames: DirectFrames,
    /// Something drawn or written has no raw handle: the frame is not whole.
    pub(super) lacks_handle: bool,
    size: [f32; 2],
    depth: Option<[f32; 2]>,
    pipeline: vk::Pipeline,
    bound: Bound,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Bound {
    layout: vk::PipelineLayout,
    instances: vk::DescriptorSet,
    texture: vk::DescriptorSet,
}

impl Recorder {
    pub(super) fn new(frames: DirectFrames, [width, height]: [u32; 2]) -> Self {
        Self {
            frames,
            lacks_handle: false,
            size: [width as f32, height as f32],
            depth: None,
            pipeline: vk::Pipeline::null(),
            bound: Bound::default(),
        }
    }

    /// Begin the draws. Every layout has the globals first, so they stay
    /// bound through the pass.
    pub(super) fn bind_globals(&mut self, globals: &BindGroup, layout: vk::PipelineLayout) {
        let Some(globals) = globals.raw else {
            self.lacks_handle = true;
            return;
        };
        self.set_depth(0.0, 1.0);
        self.bind(layout, 0, &[globals]);
    }

    fn bind(&self, layout: vk::PipelineLayout, first: u32, sets: &[vk::DescriptorSet]) {
        let commands = self.frames.commands();
        // SAFETY: a pass is being recorded, and the sets are of `layout`'s
        // layouts: wgpu checked the same pairs when it drew them.
        unsafe {
            let raw = self.frames.raw_device();
            raw.cmd_bind_descriptor_sets(commands, GRAPHICS, layout, first, sets, &[]);
        }
    }
}

impl Writes for Recorder {
    fn write(&mut self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        match buffer.raw {
            // SAFETY: written between `begin` and `begin_pass`, inside the
            // buffer (`Instances::fit`), whose usage has COPY_DST. The
            // primitives are made of four-byte words.
            Some(buffer) => unsafe { self.frames.update(buffer, offset, bytes) },
            None => self.lacks_handle = true,
        }
    }
}

impl Pass for Recorder {
    fn set_depth(&mut self, least: f32, most: f32) {
        if self.depth.replace([least, most]) == Some([least, most]) {
            return;
        }
        let [width, height] = self.size;
        // Upside down, as wgpu's clip space is.
        let viewport = vk::Viewport {
            x: 0.0,
            y: height,
            width,
            height: -height,
            min_depth: least,
            max_depth: most,
        };
        let commands = self.frames.commands();
        // SAFETY: the command buffer is being recorded.
        unsafe {
            let raw = self.frames.raw_device();
            raw.cmd_set_viewport(commands, 0, &[viewport]);
        }
    }

    fn draw(
        &mut self,
        pipeline: &Pipeline,
        instances: &BindGroup,
        texture: Option<&BindGroup>,
        range: Range<u32>,
    ) {
        let texture = match texture {
            Some(texture) => texture.raw,
            None => Some(vk::DescriptorSet::null()),
        };
        let handles = pipeline.raw.zip(instances.raw).zip(texture);
        let Some(((pipeline, instances), texture)) = handles else {
            self.lacks_handle = true;
            return;
        };
        let commands = self.frames.commands();
        if self.pipeline != pipeline.pipeline {
            self.pipeline = pipeline.pipeline;
            // SAFETY: made for a pass compatible with this one: the same
            // formats and samples (`DirectFrames::begin_pass`).
            unsafe {
                let raw = self.frames.raw_device();
                raw.cmd_bind_pipeline(commands, GRAPHICS, pipeline.pipeline);
            }
        }
        let bound = Bound {
            layout: pipeline.layout,
            instances,
            texture,
        };
        if self.bound != bound {
            self.bound = bound;
            let sets = [instances, texture];
            let is_textured = texture != vk::DescriptorSet::null();
            self.bind(pipeline.layout, 1, &sets[..1 + is_textured as usize]);
        }
        // SAFETY: everything the pipeline reads is bound.
        unsafe {
            let raw = self.frames.raw_device();
            raw.cmd_draw(commands, 4, range.len() as u32, 0, range.start);
        }
    }
}
