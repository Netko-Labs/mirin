//! mirin: frames recorded and sent without wgpu-core.
//!
//! For a frame of a few draws wgpu-core and `Queue::submit` cost several
//! times what the driver does: a texture, two views and a framebuffer for
//! the acquired image, a staging buffer for each write, trackers, a second
//! submission that only moves the image to `PRESENT_SRC_KHR`. A renderer
//! whose resources all exist already records into [`DirectFrames`] instead,
//! with the raw handles [`take_made`] gave it when it made them.
//!
//! What wgpu made stays wgpu's: these frames leave every resource in the
//! state wgpu-core last put it in. The two ways are never in flight at once
//! (`DirectFrames::finish`, `Surface::forget_submissions`), so neither has to
//! know what the other still uses.

// conventions: >300 lines — one frame from begin to submit, and its unsafe contract; split when next touched

use super::{DeviceShared, Fence, SemaphoreList, SemaphoreListMode, SemaphoreType};
use super::{conv, map_device_oom_err, map_host_device_oom_and_lost_err, map_host_device_oom_err};
use alloc::{sync::Arc, vec::Vec};
use ash::vk;
use core::{cell::Cell, time::Duration};
use std::thread_local;

/// How many frames the GPU may still work on while the next is recorded.
const SLOTS: usize = 3;

/// The most `vkCmdUpdateBuffer` takes.
const UPDATE_SIZE: usize = 65536;

const READS_INSTANCES: vk::PipelineStageFlags = vk::PipelineStageFlags::from_raw(
    vk::PipelineStageFlags::VERTEX_SHADER.as_raw()
        | vk::PipelineStageFlags::FRAGMENT_SHADER.as_raw(),
);
const TESTS_DEPTH: vk::PipelineStageFlags = vk::PipelineStageFlags::from_raw(
    vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS.as_raw()
        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS.as_raw(),
);

/// The raw handles of what this thread made last, of each kind.
#[derive(Clone, Copy, Debug, Default)]
pub struct Made {
    pub pipeline_layout: Option<vk::PipelineLayout>,
    pub pipeline: Option<vk::Pipeline>,
    pub bind_group: Option<vk::DescriptorSet>,
}

thread_local! {
    static MADE: Cell<Made> = const {
        Cell::new(Made { pipeline_layout: None, pipeline: None, bind_group: None })
    };
}

pub(super) fn note_made(note: impl FnOnce(&mut Made)) {
    let mut made = MADE.get();
    note(&mut made);
    MADE.set(made);
}

/// What this thread made since it was last asked. wgpu has no `as_hal` for
/// pipelines and bind groups, and makes them while the caller waits.
pub fn take_made() -> Made {
    MADE.take()
}

/// The depth buffer of a frame, copied from its view: who asks for the view
/// holds a lock of wgpu-core's meanwhile, which can't be taken twice.
#[derive(Clone, Copy, Debug)]
pub struct DirectDepth {
    image: vk::Image,
    view: vk::ImageView,
    format: vk::Format,
    layout: vk::ImageLayout,
}

impl DirectDepth {
    pub fn of(view: &super::TextureView) -> Self {
        // As wgpu-core has a view without stencil in the pass that writes it, and after.
        let usage = wgt::TextureUses::DEPTH_WRITE | wgt::TextureUses::STENCIL_READ;
        Self {
            image: view.raw_texture,
            view: view.raw,
            format: view.raw_format,
            layout: conv::derive_image_layout(usage, view.format),
        }
    }
}

/// The pass of a frame: one color image, cleared and drawn within `area`.
#[derive(Debug)]
pub struct DirectPass {
    pub image: vk::Image,
    pub format: wgt::TextureFormat,
    pub extent: vk::Extent2D,
    /// Cleared, and not kept after the pass.
    pub depth: Option<DirectDepth>,
    /// `UNDEFINED` when `area` is all of the image and what it holds is not needed.
    pub before: vk::ImageLayout,
    pub after: vk::ImageLayout,
    pub area: vk::Rect2D,
    pub clear: [f32; 4],
}

#[derive(Debug)]
struct Slot {
    commands: vk::CommandBuffer,
    /// The frame it was last sent with.
    sent: u64,
}

#[derive(Debug)]
struct Target {
    image: vk::Image,
    depth: vk::ImageView,
    pass: vk::RenderPass,
    view: vk::ImageView,
    framebuffer: vk::Framebuffer,
}

/// Command buffers used in turn, and the images they draw into.
///
/// One frame is `ready`, `begin`, any `update`s, `begin_pass`, draws recorded by the
/// caller, `end_pass`, `submit`.
#[expect(missing_debug_implementations, reason = "as the device it holds")]
pub struct DirectFrames {
    device: Arc<DeviceShared>,
    pool: vk::CommandPool,
    slots: Vec<Slot>,
    /// Reaches a frame's number when the GPU is done with it.
    done: vk::Semaphore,
    fence: Fence,
    sent: u64,
    finished: u64,
    targets: Vec<Target>,
    /// The depth view known to be in the layout it is drawn with.
    settled_depth: vk::ImageView,
    /// Nothing says what wgpu-core wrote last, so the first frame after its
    /// own waits for all of it.
    follows_core: bool,
    has_updates: bool,
}

impl DirectFrames {
    /// `None` when the device has no timeline semaphores.
    pub fn new(device: &super::Device) -> Result<Option<Self>, crate::DeviceError> {
        let shared = &device.shared;
        if !shared.private_caps.timeline_semaphores {
            return Ok(None);
        }
        let raw = &shared.raw;
        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(shared.family_index)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let mut timeline = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        let semaphore_info = vk::SemaphoreCreateInfo::default().push_next(&mut timeline);
        // SAFETY: the device is alive, and has timeline semaphores (asked above).
        let done = unsafe { raw.create_semaphore(&semaphore_info, None) }
            .map_err(map_host_device_oom_err)?;
        let mut frames = Self {
            device: Arc::clone(shared),
            pool: vk::CommandPool::null(),
            slots: Vec::new(),
            done,
            fence: Fence::TimelineSemaphore(done),
            sent: 0,
            finished: 0,
            targets: Vec::new(),
            settled_depth: vk::ImageView::null(),
            follows_core: true,
            has_updates: false,
        };
        // SAFETY: the family is the one the device was made with.
        frames.pool = unsafe { raw.create_command_pool(&pool_info, None) }
            .map_err(map_host_device_oom_err)?;
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(frames.pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(SLOTS as u32);
        // SAFETY: the pool was just made from this device, and nothing else uses it.
        let commands =
            unsafe { raw.allocate_command_buffers(&info) }.map_err(map_host_device_oom_err)?;
        let slots = commands.into_iter();
        frames.slots = slots.map(|commands| Slot { commands, sent: 0 }).collect();
        Ok(Some(frames))
    }

    pub fn raw_device(&self) -> &ash::Device {
        &self.device.raw
    }

    /// What `Surface::acquire_texture` waits for before it uses a semaphore
    /// of an earlier one of these frames again.
    pub fn fence(&self) -> &Fence {
        &self.fence
    }

    fn slot(&self) -> usize {
        self.sent as usize % SLOTS
    }

    /// The command buffer of the frame that is being recorded.
    pub fn commands(&self) -> vk::CommandBuffer {
        self.slots[self.slot()].commands
    }

    fn wait(&mut self, frame: u64, timeout: Duration) -> Result<bool, crate::DeviceError> {
        if frame <= self.finished {
            return Ok(true);
        }
        // Mostly all is done long since, and one question says so for every
        // frame sent.
        let extension = self.device.extension_fns.timeline_semaphore.as_ref();
        self.finished = self.fence.get_latest(&self.device.raw, extension)?;
        if frame <= self.finished {
            return Ok(true);
        }
        let timeout = timeout.as_nanos() as u64;
        let is_done = self.device.wait_for_fence(&self.fence, frame, timeout)?;
        if is_done {
            self.finished = self.finished.max(frame);
        }
        Ok(is_done)
    }

    /// Whether the GPU is known to be done with every frame sent.
    pub fn is_idle(&self) -> bool {
        self.finished == self.sent
    }

    /// Wait until the GPU is done with every frame sent. wgpu-core's come
    /// next, or the resources these used go away.
    pub fn finish(&mut self, timeout: Duration) -> Result<bool, crate::DeviceError> {
        self.follows_core = true;
        self.wait(self.sent, timeout)
    }

    /// Forget the images drawn into, before their swapchain or the depth
    /// view goes away.
    ///
    /// # Safety
    ///
    /// - `finish` was called after the last `submit`, and gave `true` or an error.
    pub unsafe fn forget_targets(&mut self) {
        self.settled_depth = vk::ImageView::null();
        for target in self.targets.drain(..) {
            // SAFETY: made by this device in `target`; the caller says no frame uses them any more.
            unsafe {
                self.device
                    .raw
                    .destroy_framebuffer(target.framebuffer, None);
                self.device.raw.destroy_image_view(target.view, None);
            }
        }
    }

    /// Whether the GPU is done, in time, with the frame that used the next
    /// one's command buffer.
    pub fn ready(&mut self, timeout: Duration) -> Result<bool, crate::DeviceError> {
        self.wait(self.slots[self.slot()].sent, timeout)
    }

    /// Start a frame, which must be `ready`.
    pub fn begin(&mut self) -> Result<(), crate::DeviceError> {
        debug_assert!(self.slots[self.slot()].sent <= self.finished);
        self.has_updates = false;
        let info = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: the GPU is done with this buffer (`ready`), and its pool lets each be reset alone.
        unsafe { self.device.raw.begin_command_buffer(self.commands(), &info) }
            .map_err(map_host_device_oom_err)
    }

    fn barrier(
        &self,
        (from, to): (vk::PipelineStageFlags, vk::PipelineStageFlags),
        memory: &[vk::MemoryBarrier],
        images: &[vk::ImageMemoryBarrier],
    ) {
        let none = vk::DependencyFlags::empty();
        let commands = self.commands();
        // SAFETY: the buffer is recording and outside a pass at every call here, and the images are the pass's.
        unsafe {
            let raw = &self.device.raw;
            raw.cmd_pipeline_barrier(commands, from, to, none, memory, &[], images)
        };
    }

    /// Write `bytes` into `buffer` before the pass. The bytes travel in the
    /// command buffer, so frames in flight still read what they were given.
    ///
    /// # Safety
    ///
    /// - A frame was begun, and its pass was not.
    /// - `buffer` can be copied to, holds `offset..offset + bytes.len()`, and
    ///   both are multiples of four.
    pub unsafe fn update(&mut self, buffer: vk::Buffer, offset: u64, bytes: &[u8]) {
        if !self.has_updates {
            self.has_updates = true;
            // After what earlier frames read and wrote.
            let write = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
            let from = READS_INSTANCES | vk::PipelineStageFlags::TRANSFER;
            self.barrier((from, vk::PipelineStageFlags::TRANSFER), &[write], &[]);
        }
        for (index, part) in bytes.chunks(UPDATE_SIZE).enumerate() {
            let offset = offset + (index * UPDATE_SIZE) as u64;
            // SAFETY: the caller's contract, and no part is over `vkCmdUpdateBuffer`'s limit.
            unsafe {
                let raw = &self.device.raw;
                raw.cmd_update_buffer(self.commands(), buffer, offset, part)
            };
        }
    }

    /// # Safety
    ///
    /// - A frame was begun. `pass.image` is of the device, not in use by
    ///   anything that was not waited for, in the layout `pass.before`.
    /// - `forget_targets` is called before `pass.image` or `pass.depth` goes.
    /// - The draws stay within `pass.area`, which lies in the image.
    pub unsafe fn begin_pass(&mut self, pass: &DirectPass) -> Result<(), crate::DeviceError> {
        let color = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
        let mut stages = (color, color);
        let mut memory = Vec::new();
        if self.follows_core {
            self.follows_core = false;
            stages.0 |= vk::PipelineStageFlags::ALL_COMMANDS;
            stages.1 |= vk::PipelineStageFlags::ALL_COMMANDS;
            memory.push(
                vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                    .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE),
            );
        } else if self.has_updates {
            stages.0 |= vk::PipelineStageFlags::TRANSFER;
            stages.1 |= READS_INSTANCES;
            memory.push(
                vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::UNIFORM_READ),
            );
        }
        let color_write =
            vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE;
        let mut images = Vec::with_capacity(2);
        // The stage chains to the acquire semaphore's, see `submit`.
        images.push(
            image_barrier(pass.image, vk::ImageAspectFlags::COLOR)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(color_write)
                .old_layout(pass.before)
                .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
        );
        if let Some(depth) = pass.depth {
            stages.0 |= TESTS_DEPTH;
            stages.1 |= TESTS_DEPTH;
            let depth_write = vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE;
            let is_settled = self.settled_depth == depth.view;
            self.settled_depth = depth.view;
            images.push(
                image_barrier(depth.image, vk::ImageAspectFlags::DEPTH)
                    .src_access_mask(depth_write)
                    .dst_access_mask(depth_write | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ)
                    .old_layout(match is_settled {
                        true => depth.layout,
                        false => vk::ImageLayout::UNDEFINED,
                    })
                    .new_layout(depth.layout),
            );
        }
        self.barrier(stages, &memory, &images);

        let (render_pass, framebuffer) = self.target(pass)?;
        let clear = [
            vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: pass.clear,
                },
            },
            vk::ClearValue::default(),
        ];
        let info = vk::RenderPassBeginInfo::default()
            .render_pass(render_pass)
            .framebuffer(framebuffer)
            .render_area(pass.area)
            .clear_values(&clear[..1 + pass.depth.is_some() as usize]);
        let commands = self.commands();
        // SAFETY: the buffer is recording; `target` made the pass and framebuffer for
        // these very images, now in its layouts.
        unsafe {
            let raw = &self.device.raw;
            raw.cmd_set_scissor(commands, 0, &[pass.area]);
            raw.cmd_begin_render_pass(commands, &info, vk::SubpassContents::INLINE);
        }
        Ok(())
    }

    /// # Safety
    ///
    /// - `pass` is the one that was begun.
    pub unsafe fn end_pass(&mut self, pass: &DirectPass) -> Result<(), crate::DeviceError> {
        // SAFETY: `begin_pass` began one, as the caller says.
        unsafe { self.device.raw.cmd_end_render_pass(self.commands()) };
        let (stage, access) = if pass.after == vk::ImageLayout::PRESENT_SRC_KHR {
            // Presenting waits for a semaphore, which makes the image visible.
            (
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::AccessFlags::empty(),
            )
        } else {
            let access = vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE;
            (vk::PipelineStageFlags::ALL_COMMANDS, access)
        };
        let after = image_barrier(pass.image, vk::ImageAspectFlags::COLOR)
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(access)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(pass.after);
        let color = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
        self.barrier((color, stage), &[], &[after]);
        // SAFETY: the buffer is recording, and its pass was just ended.
        unsafe { self.device.raw.end_command_buffer(self.commands()) }
            .map_err(map_host_device_oom_err)
    }

    /// Send the frame; `acquired` is the swapchain's image it draws into.
    ///
    /// # Safety
    ///
    /// - `end_pass` was called.
    /// - `acquired` was acquired with `fence`, for this frame.
    pub unsafe fn submit(
        &mut self,
        queue: &super::Queue,
        acquired: Option<&super::SurfaceTexture>,
    ) -> Result<(), crate::DeviceError> {
        let frame = self.sent + 1;
        let mut waits = SemaphoreList::new(SemaphoreListMode::Wait);
        let mut signals = SemaphoreList::new(SemaphoreListMode::Signal);
        if let Some(acquired) = acquired {
            let mut semaphores = acquired.metadata.get_semaphore_guard();
            semaphores.set_used_fence_value(frame);
            if let Some(acquire) = semaphores.get_acquire_wait_semaphore() {
                waits.push_wait(acquire, vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT);
            }
            signals.push_signal(semaphores.get_submit_signal_semaphore(&self.device)?);
        }
        signals.push_signal(SemaphoreType::Timeline(self.done, frame));
        let commands = [self.commands()];
        let info = vk::SubmitInfo::default().command_buffers(&commands);
        let mut timeline = core::mem::MaybeUninit::uninit();
        let info = SemaphoreList::add_to_submit(&mut waits, &mut signals, info, &mut timeline);
        let fence = vk::Fence::null();
        let exclusive = queue.exclusive.lock();
        // SAFETY: the buffer was ended and is not in flight; the lock is what the queue
        // asks for, and the semaphores live as long as the swapchain and `self`.
        unsafe { self.device.raw.queue_submit(queue.raw, &[info], fence) }
            .map_err(map_host_device_oom_and_lost_err)?;
        drop(exclusive);
        let slot = self.slot();
        self.slots[slot].sent = frame;
        self.sent = frame;
        Ok(())
    }

    /// The pass wgpu-core would draw with, and the framebuffer on `pass`'s images.
    fn target(
        &mut self,
        pass: &DirectPass,
    ) -> Result<(vk::RenderPass, vk::Framebuffer), crate::DeviceError> {
        let depth = pass.depth.map_or(vk::ImageView::null(), |depth| depth.view);
        let known = |target: &&Target| target.image == pass.image && target.depth == depth;
        if let Some(target) = self.targets.iter().find(known) {
            return Ok((target.pass, target.framebuffer));
        }
        let format = self.device.private_caps.map_texture_format(pass.format);
        let clears = crate::AttachmentOps::LOAD_CLEAR;
        let color = super::ColorAttachmentKey {
            base: super::AttachmentKey {
                format,
                layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                ops: clears | crate::AttachmentOps::STORE,
            },
            resolve: None,
        };
        let depth_stencil = pass.depth.map(|depth| super::DepthStencilAttachmentKey {
            base: super::AttachmentKey {
                format: depth.format,
                layout: depth.layout,
                ops: clears | crate::AttachmentOps::STORE_DISCARD,
            },
            stencil_ops: crate::AttachmentOps::LOAD_DONT_CARE | crate::AttachmentOps::STORE_DISCARD,
        });
        let render_pass = self.device.make_render_pass(super::RenderPassKey {
            colors: [Some(color)].into_iter().collect(),
            depth_stencil,
            sample_count: 1,
            ..Default::default()
        })?;
        let view_info = vk::ImageViewCreateInfo::default()
            .image(pass.image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(whole(vk::ImageAspectFlags::COLOR));
        let raw = &self.device.raw;
        // SAFETY: the image is alive and of this format, as `begin_pass`'s caller says.
        let view =
            unsafe { raw.create_image_view(&view_info, None) }.map_err(map_host_device_oom_err)?;
        let views = [view, depth];
        let info = vk::FramebufferCreateInfo::default()
            .render_pass(render_pass)
            .attachments(&views[..1 + pass.depth.is_some() as usize])
            .width(pass.extent.width)
            .height(pass.extent.height)
            .layers(1);
        // SAFETY: the views and the pass are of this device, and of the formats the pass was made for.
        let framebuffer = unsafe { raw.create_framebuffer(&info, None) }.map_err(|error| {
            // SAFETY: just made, and no framebuffer took it.
            unsafe { raw.destroy_image_view(view, None) };
            map_device_oom_err(error)
        })?;
        self.targets.push(Target {
            image: pass.image,
            depth,
            pass: render_pass,
            view,
            framebuffer,
        });
        Ok((render_pass, framebuffer))
    }
}

impl Drop for DirectFrames {
    fn drop(&mut self) {
        // Still busy after so long: left to the device, not freed under the GPU.
        if let Ok(false) = self.finish(Duration::from_secs(5)) {
            return;
        }
        // SAFETY: every frame is finished, or the device is lost and uses nothing any more.
        unsafe {
            self.forget_targets();
            self.device.raw.destroy_command_pool(self.pool, None);
            self.device.raw.destroy_semaphore(self.done, None);
        }
    }
}

fn whole(aspect: vk::ImageAspectFlags) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: aspect,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    }
}

fn image_barrier(
    image: vk::Image,
    aspect: vk::ImageAspectFlags,
) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .image(image)
        .subresource_range(whole(aspect))
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
}
