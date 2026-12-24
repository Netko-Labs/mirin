//! mirin: a window's primitives on the GPU, kept from frame to frame: each
//! array has its buffer, and a frame writes what differs from the last one
//! (upstream writes the whole scene and makes its bind groups each frame).

use crate::wgpu_atlas::Rewritten;
use crate::wgpu_damage::{Damage, Drawn, bytes_of, compare};
use crate::wgpu_renderer::WgpuBindGroupLayouts;
use anyhow::Result;
use sumi::{
    AtlasTile, MonochromeSprite, PaintedPath, PolychromeSprite, Quad, Scene, Shadow,
    SubpixelSprite, Underline,
};

const LEAST_BUFFER_SIZE: u64 = 4 * 1024;

pub(crate) struct Gpu<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) layouts: &'a WgpuBindGroupLayouts,
    pub(crate) max_buffer_size: u64,
}

#[derive(Default)]
pub(crate) struct Instances {
    pub(crate) quads: Kept<Quad>,
    pub(crate) shadows: Kept<Shadow>,
    pub(crate) underlines: Kept<Underline>,
    pub(crate) monochrome_sprites: Kept<MonochromeSprite>,
    pub(crate) subpixel_sprites: Kept<SubpixelSprite>,
    pub(crate) polychrome_sprites: Kept<PolychromeSprite>,
    pub(crate) paths: KeptPaths,
}

impl Instances {
    /// Write what `scene` changes, and say where it shows. `rewritten` is
    /// what the atlas shows anew under sprites that did not change.
    pub(crate) fn write(
        &mut self,
        scene: &Scene,
        rewritten: &Rewritten,
        gpu: &Gpu,
    ) -> Result<Damage> {
        let mut damage = Damage::Nothing;
        let changed = &mut damage;
        self.quads.write("quads", &scene.quads, gpu, changed)?;
        self.shadows
            .write("shadows", &scene.shadows, gpu, changed)?;
        self.underlines
            .write("underlines", &scene.underlines, gpu, changed)?;
        self.monochrome_sprites.write(
            "monochrome_sprites",
            &scene.monochrome_sprites,
            gpu,
            changed,
        )?;
        self.subpixel_sprites
            .write("subpixel_sprites", &scene.subpixel_sprites, gpu, changed)?;
        self.polychrome_sprites.write(
            "polychrome_sprites",
            &scene.polychrome_sprites,
            gpu,
            changed,
        )?;
        self.paths.write(&scene.paths, gpu, changed)?;
        if !rewritten.is_empty() {
            add_rewritten(&scene.monochrome_sprites, rewritten, changed);
            add_rewritten(&scene.subpixel_sprites, rewritten, changed);
            add_rewritten(&scene.polychrome_sprites, rewritten, changed);
        }
        Ok(damage)
    }
}

trait Sprite: Drawn {
    fn tile(&self) -> &AtlasTile;
}

impl Sprite for MonochromeSprite {
    fn tile(&self) -> &AtlasTile {
        &self.tile
    }
}

impl Sprite for SubpixelSprite {
    fn tile(&self) -> &AtlasTile {
        &self.tile
    }
}

impl Sprite for PolychromeSprite {
    fn tile(&self) -> &AtlasTile {
        &self.tile
    }
}

fn add_rewritten(sprites: &[impl Sprite], rewritten: &Rewritten, damage: &mut Damage) {
    for sprite in sprites {
        if rewritten.shows_in(sprite.tile()) {
            damage.add_drawn(sprite);
        }
    }
}

/// One array of primitives and its buffer, made with the first of them.
pub(crate) struct Kept<T> {
    drawn: Vec<T>,
    gpu: Option<(wgpu::Buffer, wgpu::BindGroup)>,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            drawn: Vec::new(),
            gpu: None,
        }
    }
}

impl<T: Drawn + Copy> Kept<T> {
    pub(crate) fn bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.gpu.as_ref().map(|(_, bind_group)| bind_group)
    }

    fn write(&mut self, label: &str, drawn: &[T], gpu: &Gpu, damage: &mut Damage) -> Result<()> {
        let mut changed = compare(&self.drawn, drawn, damage);
        if self.drawn.len() == drawn.len() {
            self.drawn[changed.clone()].copy_from_slice(&drawn[changed.clone()]);
        } else {
            self.drawn.truncate(changed.start);
            self.drawn.extend_from_slice(&drawn[changed.start..]);
        }
        if changed.is_empty() {
            return Ok(());
        }
        let bytes = bytes_of(drawn);
        let buffer = self.gpu.as_ref().map(|(buffer, _)| buffer);
        if buffer.is_none_or(|buffer| buffer.size() < bytes.len() as u64) {
            let buffer = create_buffer(label, bytes.len() as u64, gpu)?;
            let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &gpu.layouts.instances,
                entries: &[entry(0, &buffer)],
            });
            self.gpu = Some((buffer, bind_group));
            changed = 0..drawn.len();
        }
        if let Some((buffer, _)) = &self.gpu {
            let stride = size_of::<T>();
            let changed = changed.start * stride..changed.end * stride;
            gpu.queue
                .write_buffer(buffer, changed.start as u64, &bytes[changed]);
        }
        Ok(())
    }
}

/// The scene's paths, flattened into three arrays that point into each
/// other: all are written when one path changed.
#[derive(Default)]
pub(crate) struct KeptPaths {
    drawn: Vec<PaintedPath>,
    /// The tiles, the curves and the paints.
    gpu: Option<([wgpu::Buffer; 3], wgpu::BindGroup)>,
}

impl KeptPaths {
    pub(crate) fn bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.gpu.as_ref().map(|(_, bind_group)| bind_group)
    }

    fn write(&mut self, drawn: &[PaintedPath], gpu: &Gpu, damage: &mut Damage) -> Result<()> {
        let changed = compare(&self.drawn, drawn, damage);
        if self.drawn.len() == drawn.len() && changed.is_empty() {
            return Ok(());
        }
        self.drawn.clear();
        self.drawn.extend_from_slice(drawn);
        let mut paints = Vec::with_capacity(drawn.len());
        let mut curves = Vec::new();
        let mut tiles = Vec::new();
        for path in drawn {
            path.append_to(&mut paints, &mut curves, &mut tiles);
        }
        let arrays = [bytes_of(&tiles), bytes_of(&curves), bytes_of(&paints)];
        let fits = self.gpu.as_ref().is_some_and(|(buffers, _)| {
            let mut sizes = buffers.iter().map(wgpu::Buffer::size).zip(arrays);
            sizes.all(|(size, bytes)| bytes.len() as u64 <= size)
        });
        if !fits {
            let create = |label, bytes: &[u8]| create_buffer(label, bytes.len() as u64, gpu);
            let buffers = [
                create("path_tiles", arrays[0])?,
                create("path_curves", arrays[1])?,
                create("path_paints", arrays[2])?,
            ];
            let [tiles, curves, paints] = &buffers;
            let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("path_tiles"),
                layout: &gpu.layouts.path_tiles,
                entries: &[entry(0, tiles), entry(1, curves), entry(2, paints)],
            });
            self.gpu = Some((buffers, bind_group));
        }
        if let Some((buffers, _)) = &self.gpu {
            for (buffer, bytes) in buffers.iter().zip(arrays) {
                if !bytes.is_empty() {
                    gpu.queue.write_buffer(buffer, 0, bytes);
                }
            }
        }
        Ok(())
    }
}

fn entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn create_buffer(label: &str, needed: u64, gpu: &Gpu) -> Result<wgpu::Buffer> {
    let size = needed
        .next_power_of_two()
        .max(LEAST_BUFFER_SIZE)
        .min(gpu.max_buffer_size);
    anyhow::ensure!(
        size >= needed,
        "{label} need {needed} bytes, above the maximum of {}",
        gpu.max_buffer_size
    );
    Ok(gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    }))
}
