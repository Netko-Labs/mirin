//! mirin: the pictures and glyphs a window paints with, in plain memory.
//! Laid out as the GPU's atlas is (`wgpu_atlas.rs`), so a scene's tiles are
//! where they would be there.

use anyhow::{Context as _, Result};
use collections::FxHashSet;
use etagere::{BucketedAtlasAllocator, size2};
use parking_lot::{Mutex, MutexGuard};
use std::borrow::Cow;
use sumi::{
    AtlasBackend, AtlasKey, AtlasState, AtlasTextureId, AtlasTextureKind, AtlasTextureList,
    AtlasTile, Bounds, DevicePixels, PlatformAtlas, Point, Size,
};

const TEXTURE_SIZE: i32 = 1024;
const FIRST_COLOR_TEXTURE_SIZE: i32 = 512;
const LARGEST_TEXTURE_SIZE: i32 = 16384;

/// The atlas of a window without a GPU.
pub struct CpuAtlas(Mutex<AtlasState<Textures>>);

/// Its textures, held while a frame is painted.
pub(super) struct Locked<'a>(MutexGuard<'a, AtlasState<Textures>>);

#[derive(Default)]
struct Textures {
    lists: [AtlasTextureList<Texture>; 3],
    /// The tiles written since the last frame.
    written: FxHashSet<(AtlasTextureId, i32, i32)>,
}

pub(super) struct Texture {
    id: AtlasTextureId,
    allocator: BucketedAtlasAllocator,
    tiles: u32,
    pub(super) bytes: Vec<u8>,
    pub(super) width: usize,
    pub(super) height: usize,
}

impl Texture {
    pub(super) fn pixel_size(&self) -> usize {
        pixel_size(self.id.kind)
    }

    /// A row of pixels' bytes, from `x` on.
    #[inline]
    pub(super) fn row(&self, x: usize, y: usize, count: usize) -> &[u8] {
        let size = self.pixel_size();
        let start = (y * self.width + x) * size;
        &self.bytes[start..start + count * size]
    }
}

fn pixel_size(kind: AtlasTextureKind) -> usize {
    match kind {
        AtlasTextureKind::Monochrome => 1,
        AtlasTextureKind::Subpixel | AtlasTextureKind::Polychrome => 4,
    }
}

fn list_of(kind: AtlasTextureKind) -> usize {
    match kind {
        AtlasTextureKind::Monochrome => 0,
        AtlasTextureKind::Subpixel => 1,
        AtlasTextureKind::Polychrome => 2,
    }
}

impl Default for CpuAtlas {
    fn default() -> Self {
        Self(Mutex::new(AtlasState::new(Textures::default())))
    }
}

impl CpuAtlas {
    pub(super) fn lock(&self) -> Locked<'_> {
        Locked(self.0.lock())
    }
}

impl Locked<'_> {
    pub(super) fn texture(&self, id: AtlasTextureId) -> Option<&Texture> {
        let list = &self.0.backend.lists[list_of(id.kind)];
        list.textures.get(id.index as usize)?.as_ref()
    }

    /// The tiles written since this was last asked.
    pub(super) fn take_written(&mut self) -> Written {
        Written(std::mem::take(&mut self.0.backend.written))
    }
}

/// Tiles with something new in them, which a sprite may show already.
pub(super) struct Written(FxHashSet<(AtlasTextureId, i32, i32)>);

impl Written {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn shows_in(&self, tile: &AtlasTile) -> bool {
        let origin = tile.bounds.origin;
        self.0.contains(&(tile.texture_id, origin.x.0, origin.y.0))
    }
}

impl PlatformAtlas for CpuAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        self.0.lock().get_or_insert_with(key, build)
    }

    fn remove(&self, key: &AtlasKey) {
        self.0.lock().remove(key);
    }
}

impl AtlasBackend for Textures {
    fn insert(
        &mut self,
        kind: AtlasTextureKind,
        size: Size<DevicePixels>,
        bytes: &[u8],
    ) -> Result<AtlasTile> {
        let found = self.lists[list_of(kind)]
            .iter_mut()
            .rev()
            .find_map(|texture| texture.allocate(size));
        let tile = match found {
            Some(tile) => tile,
            None => self
                .push(kind, size)
                .and_then(|texture| texture.allocate(size))
                .context("failed to allocate")?,
        };
        let list = &mut self.lists[list_of(kind)];
        let texture = list.textures[tile.texture_id.index as usize].as_mut();
        texture.context("the tile's texture")?.write(&tile, bytes);
        let origin = tile.bounds.origin;
        self.written
            .insert((tile.texture_id, origin.x.0, origin.y.0));
        Ok(tile)
    }

    fn remove(&mut self, tile: AtlasTile) {
        let index = tile.texture_id.index as usize;
        let list = &mut self.lists[list_of(tile.texture_id.kind)];
        let Some(Some(texture)) = list.textures.get_mut(index) else {
            return;
        };
        texture.allocator.deallocate(tile.tile_id.into());
        texture.tiles -= 1;
        if texture.tiles == 0 {
            list.textures[index] = None;
            list.free_list.push(index);
        }
    }
}

impl Textures {
    fn push(&mut self, kind: AtlasTextureKind, least: Size<DevicePixels>) -> Option<&mut Texture> {
        let list = &mut self.lists[list_of(kind)];
        let is_first = list.textures.iter().all(Option::is_none);
        let usual = if is_first && kind != AtlasTextureKind::Monochrome {
            FIRST_COLOR_TEXTURE_SIZE
        } else {
            TEXTURE_SIZE
        };
        let side = |least: DevicePixels| least.0.min(LARGEST_TEXTURE_SIZE).max(usual);
        let (width, height) = (side(least.width), side(least.height));
        let index = list.free_list.pop().unwrap_or(list.textures.len());
        let texture = Texture {
            id: AtlasTextureId {
                index: index as u32,
                kind,
            },
            allocator: BucketedAtlasAllocator::new(size2(width, height)),
            tiles: 0,
            // Pages nothing is written to take no memory.
            bytes: vec![0; width as usize * height as usize * pixel_size(kind)],
            width: width as usize,
            height: height as usize,
        };
        if index == list.textures.len() {
            list.textures.push(None);
        }
        Some(list.textures[index].insert(texture))
    }
}

impl Texture {
    fn allocate(&mut self, size: Size<DevicePixels>) -> Option<AtlasTile> {
        let allocated = self
            .allocator
            .allocate(size2(size.width.0, size.height.0))?;
        self.tiles += 1;
        Some(AtlasTile {
            texture_id: self.id,
            tile_id: allocated.id.into(),
            padding: 0,
            bounds: Bounds {
                origin: Point {
                    x: DevicePixels(allocated.rectangle.min.x),
                    y: DevicePixels(allocated.rectangle.min.y),
                },
                size,
            },
        })
    }

    fn write(&mut self, tile: &AtlasTile, bytes: &[u8]) {
        let pixel_size = self.pixel_size();
        let row_size = tile.bounds.size.width.0 as usize * pixel_size;
        if row_size == 0 {
            return;
        }
        let (x, y) = (tile.bounds.origin.x.0, tile.bounds.origin.y.0);
        let mut start = (y as usize * self.width + x as usize) * pixel_size;
        for row in bytes.chunks_exact(row_size) {
            self.bytes[start..start + row_size].copy_from_slice(row);
            start += self.width * pixel_size;
        }
    }
}
