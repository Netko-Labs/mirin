//! mirin: the atlas of a window painted by the processor, which can hand
//! over to a GPU's when the window needs what only a GPU paints (another
//! process's buffers). The window keeps one atlas for good, so this one
//! stays and what is behind it changes.

use super::atlas::CpuAtlas;
use crate::WgpuAtlas;
use anyhow::Result;
use parking_lot::RwLock;
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sumi::{AtlasKey, AtlasTile, DevicePixels, PlatformAtlas, Size};

enum Behind {
    Cpu(Arc<CpuAtlas>),
    Gpu(Arc<WgpuAtlas>),
}

/// A window's atlas, its processor's or its GPU's.
pub struct PaintAtlas {
    behind: RwLock<Behind>,
    wants_gpu: AtomicBool,
}

impl PaintAtlas {
    pub fn new(cpu: Arc<CpuAtlas>) -> Self {
        Self {
            behind: RwLock::new(Behind::Cpu(cpu)),
            wants_gpu: AtomicBool::new(false),
        }
    }

    /// Whether it was asked for what only a GPU's atlas has.
    pub fn wants_gpu(&self) -> bool {
        self.wants_gpu.load(Ordering::Relaxed)
    }

    /// From now on `gpu`'s. What the processor's had is gone: tiles are
    /// made again as the next frames ask for them.
    pub fn hand_over(&self, gpu: Arc<WgpuAtlas>) {
        *self.behind.write() = Behind::Gpu(gpu);
    }

    fn with<R>(&self, run: impl FnOnce(&dyn PlatformAtlas) -> R) -> R {
        match &*self.behind.read() {
            Behind::Cpu(atlas) => run(&**atlas),
            Behind::Gpu(atlas) => run(&**atlas),
        }
    }

    fn is_cpu(&self) -> bool {
        matches!(&*self.behind.read(), Behind::Cpu(_))
    }
}

impl PlatformAtlas for PaintAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        self.with(|atlas| atlas.get_or_insert_with(key, build))
    }

    fn remove(&self, key: &AtlasKey) {
        self.with(|atlas| atlas.remove(key));
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn import_dmabuf(&self, image: &sumi::DmaBufImage) -> Result<Option<AtlasTile>> {
        if self.is_cpu() {
            self.wants_gpu.store(true, Ordering::Relaxed);
            return Ok(None);
        }
        self.with(|atlas| atlas.import_dmabuf(image))
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn release_dmabuf(&self, id: u64) {
        self.with(|atlas| atlas.release_dmabuf(id));
    }

    /// None while the processor paints: a producer asks before every
    /// connection, and may send mapped frames, which it paints. Only a
    /// dmabuf that comes (`import_dmabuf`) hands the window to the GPU.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn dmabuf_modifiers(&self, fourcc: u32) -> Vec<u64> {
        if self.is_cpu() {
            return Vec::new();
        }
        self.with(|atlas| atlas.dmabuf_modifiers(fourcc))
    }

    #[cfg(any(test, feature = "test-support"))]
    fn contains(&self, key: &AtlasKey) -> bool {
        self.with(|atlas| atlas.contains(key))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use sumi::DmaBufImage;

    #[test]
    fn only_a_dmabuf_that_comes_wants_the_gpu() {
        let atlas = PaintAtlas::new(Arc::new(CpuAtlas::default()));
        assert!(atlas.dmabuf_modifiers(DmaBufImage::ARGB8888).is_empty());
        assert!(!atlas.wants_gpu());
        let image = DmaBufImage {
            id: 1,
            width: 4,
            height: 4,
            fourcc: DmaBufImage::ARGB8888,
            modifier: 0,
            offset: 0,
            stride: 16,
            fd: std::fs::File::open("/dev/null").unwrap().into(),
        };
        assert!(atlas.import_dmabuf(&image).unwrap().is_none());
        assert!(atlas.wants_gpu());
    }
}
