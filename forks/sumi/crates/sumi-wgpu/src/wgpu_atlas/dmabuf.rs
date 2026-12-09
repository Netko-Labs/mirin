//! mirin: buffers another process drew into (Linux dmabufs, such as a web
//! page from a browser engine), imported through wgpu-hal's Vulkan backend
//! and drawn as polychrome sprites, so they get corner radii, clipping and
//! opacity like any image, with no copy.
//!
//! Each buffer is a texture of its own in the polychrome list, marked
//! `external`: nothing is packed into it or uploaded to it, and it leaves the
//! atlas when its producer retires the buffer ([`release_dmabuf`]), not when
//! a tile is removed. A producer reuses a few buffers in turn, so each is
//! imported once, by its id, and the import is redone if the id comes back
//! with another size, format or layout.
//!
//! Known gaps (M0 of the browser, `docs/metal.md`): the producer must have
//! finished drawing before the buffer is painted (no sync_file import yet),
//! and the texture starts as uninitialized to wgpu, so its first use
//! transitions it from `VK_IMAGE_LAYOUT_UNDEFINED` rather than acquiring it
//! from `VK_QUEUE_FAMILY_FOREIGN_EXT`. Mesa's drivers keep the contents;
//! the spec doesn't promise it.
//!
//! [`release_dmabuf`]: WgpuAtlasTextures::release_dmabuf

use super::{WgpuAtlasTexture, WgpuAtlasTextures, device_size_to_etagere};
use anyhow::{Context as _, Result, anyhow, bail};
use etagere::BucketedAtlasAllocator;
use sumi::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, Bounds, DevicePixels, DmaBufImage, Point, Size,
    TileId,
};

/// A buffer imported into the atlas, and what it was imported as.
pub(super) struct Imported {
    tile: AtlasTile,
    width: u32,
    height: u32,
    fourcc: u32,
    modifier: u64,
}

impl Imported {
    fn describes(&self, image: &DmaBufImage) -> bool {
        self.width == image.width
            && self.height == image.height
            && self.fourcc == image.fourcc
            && self.modifier == image.modifier
    }
}

/// The texture format that samples a buffer of `fourcc` with its own alpha.
fn texture_format(fourcc: u32) -> Result<wgpu::TextureFormat> {
    match fourcc {
        DmaBufImage::ARGB8888 => Ok(wgpu::TextureFormat::Bgra8Unorm),
        DmaBufImage::ABGR8888 => Ok(wgpu::TextureFormat::Rgba8Unorm),
        other => bail!(
            "dmabuf format {:?} is not drawn (only AR24 and AB24)",
            String::from_utf8_lossy(&other.to_le_bytes())
        ),
    }
}

/// The Vulkan format a buffer of `fourcc` is imported as.
fn vulkan_format(fourcc: u32) -> Option<ash::vk::Format> {
    match fourcc {
        DmaBufImage::ARGB8888 => Some(ash::vk::Format::B8G8R8A8_UNORM),
        DmaBufImage::ABGR8888 => Some(ash::vk::Format::R8G8B8A8_UNORM),
        _ => None,
    }
}

/// `DRM_FORMAT_MOD_INVALID`: a buffer whose layout its allocator didn't say
/// (gbm_bo_create without a modifier list).
const MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;
const MOD_LINEAR: u64 = 0;

/// Refuses a buffer whose layout can't be trusted. The producer is another
/// process: given a layout that isn't the buffer's, the driver reads and
/// writes outside it, and the GPU faults (an invalid modifier did, on radv).
/// A linear buffer is checked whole; for a tiled one the driver checks the
/// size on import.
fn check_layout(image: &DmaBufImage) -> Result<()> {
    if image.modifier == MOD_INVALID {
        bail!(
            "dmabuf {} has no modifier (DRM_FORMAT_MOD_INVALID): allocate it with a modifier list",
            image.id
        );
    }
    if image.modifier != MOD_LINEAR {
        return Ok(());
    }
    let row = u64::from(image.width) * 4;
    if u64::from(image.stride) < row {
        bail!(
            "dmabuf {}: stride {} is under a {}-pixel row",
            image.id,
            image.stride,
            image.width
        );
    }
    let needs = u64::from(image.offset) + u64::from(image.stride) * u64::from(image.height);
    // The dmabuf's size, by seeking a duplicate to its end (a dmabuf's
    // offset means nothing to anyone else).
    let mut file = std::fs::File::from(image.fd.try_clone().context("duplicating the dmabuf")?);
    let size = std::io::Seek::seek(&mut file, std::io::SeekFrom::End(0))
        .context("measuring the dmabuf")?;
    if size < needs {
        bail!(
            "dmabuf {} is {size} bytes, its layout needs {needs}",
            image.id
        );
    }
    Ok(())
}

impl WgpuAtlasTextures {
    pub(super) fn import_dmabuf(&mut self, image: &DmaBufImage) -> Result<Option<AtlasTile>> {
        if let Some(imported) = self.dmabufs.get(&image.id) {
            if imported.describes(image) {
                return Ok(Some(imported.tile));
            }
            self.release_dmabuf(image.id);
        }
        if !self
            .device
            .features()
            .contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF)
        {
            return Ok(None);
        }
        if image.width == 0 || image.height == 0 {
            bail!("dmabuf {} is empty", image.id);
        }
        if image.width > self.max_texture_size || image.height > self.max_texture_size {
            bail!(
                "dmabuf {} is {}x{}, over the GPU's {} limit",
                image.id,
                image.width,
                image.height,
                self.max_texture_size
            );
        }
        let format = texture_format(image.fourcc)?;
        check_layout(image)?;
        let texture = self.create_dmabuf_texture(image, format)?;
        let tile = self.push_external(texture, format, image);
        self.dmabufs.insert(
            image.id,
            Imported {
                tile,
                width: image.width,
                height: image.height,
                fourcc: image.fourcc,
                modifier: image.modifier,
            },
        );
        Ok(Some(tile))
    }

    /// The DRM format modifiers a buffer of `fourcc` can be imported with
    /// and sampled, one plane each (`DmaBufImage` describes one). Empty when
    /// the renderer can't import buffers or doesn't draw `fourcc`.
    pub(super) fn dmabuf_modifiers(&self, fourcc: u32) -> Vec<u64> {
        if !self
            .device
            .features()
            .contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF)
        {
            return Vec::new();
        }
        let Some(format) = vulkan_format(fourcc) else {
            return Vec::new();
        };
        // SAFETY: the hal device is this wgpu device's, on Vulkan; its
        // instance and physical device outlive the query, which only reads
        // properties into the structs given (sized by the first call).
        unsafe {
            let Some(hal_device) = self.device.as_hal::<wgpu::hal::api::Vulkan>() else {
                return Vec::new();
            };
            let instance = hal_device.shared_instance().raw_instance();
            let physical = hal_device.raw_physical_device();
            let mut list = ash::vk::DrmFormatModifierPropertiesListEXT::default();
            let mut properties = ash::vk::FormatProperties2::default().push_next(&mut list);
            instance.get_physical_device_format_properties2(physical, format, &mut properties);
            let count = list.drm_format_modifier_count as usize;
            let mut modifiers = vec![ash::vk::DrmFormatModifierPropertiesEXT::default(); count];
            let mut list = ash::vk::DrmFormatModifierPropertiesListEXT::default()
                .drm_format_modifier_properties(&mut modifiers);
            let mut properties = ash::vk::FormatProperties2::default().push_next(&mut list);
            instance.get_physical_device_format_properties2(physical, format, &mut properties);
            modifiers
                .iter()
                .filter(|modifier| {
                    modifier.drm_format_modifier_plane_count == 1
                        && modifier
                            .drm_format_modifier_tiling_features
                            .contains(ash::vk::FormatFeatureFlags::SAMPLED_IMAGE)
                        && modifier.drm_format_modifier != MOD_INVALID
                })
                .map(|modifier| modifier.drm_format_modifier)
                .collect()
        }
    }

    pub(super) fn release_dmabuf(&mut self, id: u64) {
        let Some(imported) = self.dmabufs.remove(&id) else {
            return;
        };
        let list = &mut self.storage[AtlasTextureKind::Polychrome];
        let index = imported.tile.texture_id.index as usize;
        if let Some(slot) = list.textures.get_mut(index)
            && slot.as_ref().is_some_and(|texture| texture.external)
        {
            *slot = None;
            list.free_list.push(index);
        }
    }

    fn create_dmabuf_texture(
        &self,
        image: &DmaBufImage,
        format: wgpu::TextureFormat,
    ) -> Result<wgpu::Texture> {
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let fd = image.fd.try_clone().context("duplicating the dmabuf")?;
        let hal_descriptor = wgpu::hal::TextureDescriptor {
            label: Some("dmabuf"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUses::RESOURCE,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: Vec::new(),
        };
        // SAFETY: the device has VULKAN_EXTERNAL_MEMORY_DMA_BUF (checked by
        // the caller). `fd` is our own duplicate of a dmabuf the producer
        // describes with this size, format, modifier, stride and offset;
        // texture_from_dmabuf_fd takes it, and closes it on failure.
        let hal_texture = unsafe {
            let hal_device = self
                .device
                .as_hal::<wgpu::hal::api::Vulkan>()
                .context("the renderer is not on Vulkan")?;
            hal_device.texture_from_dmabuf_fd(
                fd,
                &hal_descriptor,
                image.modifier,
                u64::from(image.stride),
                u64::from(image.offset),
            )
        }
        .map_err(|error| anyhow!("importing dmabuf {}: {error}", image.id))?;
        let descriptor = wgpu::TextureDescriptor {
            label: Some("dmabuf"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        // SAFETY: hal_texture was created from this device's hal device just
        // above, with this descriptor's size, format and usage. A new VkImage
        // is in VK_IMAGE_LAYOUT_UNDEFINED, which is wgpu's UNINITIALIZED; its
        // contents are the producer's, so it counts as cleared (see the gaps
        // in the module docs).
        Ok(unsafe {
            self.device
                .create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                    hal_texture,
                    &descriptor,
                    wgpu::TextureUses::UNINITIALIZED,
                    true,
                )
        })
    }

    /// Puts `texture` in the polychrome list as an external texture, and
    /// returns the one tile that covers it.
    fn push_external(
        &mut self,
        texture: wgpu::Texture,
        format: wgpu::TextureFormat,
        image: &DmaBufImage,
    ) -> AtlasTile {
        let size = Size {
            width: DevicePixels(image.width as i32),
            height: DevicePixels(image.height as i32),
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let generation = self.next_texture_generation;
        self.next_texture_generation = self.next_texture_generation.wrapping_add(1);
        let list = &mut self.storage[AtlasTextureKind::Polychrome];
        let index = list.free_list.pop().unwrap_or(list.textures.len());
        let id = AtlasTextureId {
            index: index as u32,
            kind: AtlasTextureKind::Polychrome,
        };
        let atlas_texture = WgpuAtlasTexture {
            id,
            generation,
            allocator: BucketedAtlasAllocator::new(device_size_to_etagere(size)),
            texture,
            view,
            format,
            live_atlas_keys: 0,
            external: true,
        };
        if index == list.textures.len() {
            list.textures.push(Some(atlas_texture));
        } else {
            list.textures[index] = Some(atlas_texture);
        }
        AtlasTile {
            texture_id: id,
            tile_id: TileId(0),
            padding: 0,
            bounds: Bounds {
                origin: Point::default(),
                size,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer of `bytes` (a file, measured the way a dmabuf is).
    fn image(bytes: u64, width: u32, height: u32, stride: u32, modifier: u64) -> DmaBufImage {
        let path = std::env::temp_dir().join(format!(
            "sumi-dmabuf-{}-{bytes}-{stride}-{modifier}",
            std::process::id()
        ));
        let file = std::fs::File::create(&path).expect("a temporary file");
        file.set_len(bytes).expect("sized");
        let _ = std::fs::remove_file(&path);
        DmaBufImage {
            id: 1,
            width,
            height,
            fourcc: DmaBufImage::ARGB8888,
            modifier,
            offset: 0,
            stride,
            fd: file.into(),
        }
    }

    #[test]
    fn refuses_an_unknown_modifier() {
        assert!(check_layout(&image(3584 * 592, 852, 592, 3584, MOD_INVALID)).is_err());
    }

    #[test]
    fn checks_a_linear_buffer_whole() {
        assert!(check_layout(&image(3584 * 592, 852, 592, 3584, MOD_LINEAR)).is_ok());
        assert!(check_layout(&image(3584 * 591, 852, 592, 3584, MOD_LINEAR)).is_err());
        assert!(check_layout(&image(3000 * 592, 852, 592, 3000, MOD_LINEAR)).is_err());
    }

    #[test]
    fn leaves_a_tiled_buffer_to_the_driver() {
        assert!(check_layout(&image(4096, 852, 592, 3584, 0x0200_0000_0000_0001)).is_ok());
    }
}
