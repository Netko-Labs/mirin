// mirin: one reusable D3D11 texture per live Windows embed. A repaint of
// the same frame never opens the handle or uploads pixels a second time.
use super::*;
use anyhow::{Context, Result, ensure};
use std::os::windows::io::AsRawHandle;
use std::sync::{Arc, Weak};
use sumi::{TileId, WindowsFrame};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::{Direct3D11::ID3D11Device1, Dxgi::IDXGIKeyedMutex},
        System::Memory::{FILE_MAP_READ, MapViewOfFile, UnmapViewOfFile},
    },
    core::Interface,
};

// Normal atlas textures are indexed from zero. Keep these independent of
// the allocator and its free list, including across cached scene replays.
pub(super) const FIRST: u32 = 1 << 31;

#[derive(Default)]
pub(super) struct Surfaces {
    next: u32,
    active: Vec<Surface>,
}

struct Surface {
    owner: Weak<()>,
    sequence: Option<u64>,
    tile: AtlasTile,
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

impl Surfaces {
    pub(super) fn view(&self, index: u32) -> Option<[Option<ID3D11ShaderResourceView>; 1]> {
        let surface = self
            .active
            .iter()
            .find(|s| s.tile.texture_id.index == index)?;
        Some([Some(surface.view.clone())])
    }

    pub(super) fn retire(&mut self) {
        self.active.retain(|s| s.owner.strong_count() != 0);
    }

    pub(super) fn import(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: &WindowsFrame,
    ) -> Result<AtlasTile> {
        let (w, h, pitch, offset) = (frame.width, frame.height, frame.stride, frame.offset);
        ensure!((1..=8192).contains(&w) && (1..=8192).contains(&h));
        ensure!(pitch >= w * 4 && pitch <= 8192 * 4 && pitch % 4 == 0);
        ensure!(offset % 4 == 0 && offset % pitch + w * 4 <= pitch);
        ensure!(offset / pitch + h <= 8192);
        let size = Size {
            width: DevicePixels(w as i32),
            height: DevicePixels(h as i32),
        };
        let owner = Arc::downgrade(&frame.owner);
        let surface = match self.active.iter_mut().find(|s| s.owner.ptr_eq(&owner)) {
            Some(surface) => {
                if surface.tile.bounds.size != size {
                    *surface = Surface::new(device, owner, surface.tile.texture_id.index, size)?;
                }
                surface
            }
            None => {
                let index = FIRST | self.next;
                self.next = self.next.wrapping_add(1);
                self.active.push(Surface::new(device, owner, index, size)?);
                self.active.last_mut().unwrap()
            }
        };
        if surface.sequence != Some(frame.sequence) {
            if frame.dxgi {
                surface.copy_texture(device, context, frame)?;
            } else {
                surface.upload(context, frame)?;
            }
            surface.sequence = Some(frame.sequence);
        }
        Ok(surface.tile)
    }
}

impl Surface {
    fn new(
        device: &ID3D11Device,
        owner: Weak<()>,
        index: u32,
        size: Size<DevicePixels>,
    ) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.width.0 as u32,
            Height: size.height.0 as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut texture = None;
        let mut view = None;
        // SAFETY: the descriptor and COM output slots are live across the
        // calls. The view is created on the device that owns the texture.
        let texture = unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("missing embed texture")?;
            device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            texture
        };
        Ok(Self {
            owner,
            texture,
            view: view.context("missing embed texture view")?,
            sequence: None,
            tile: AtlasTile {
                texture_id: AtlasTextureId {
                    index,
                    kind: AtlasTextureKind::Polychrome,
                },
                tile_id: TileId(0),
                padding: 0,
                bounds: Bounds {
                    origin: Point::default(),
                    size,
                },
            },
        })
    }

    fn upload(&self, context: &ID3D11DeviceContext, frame: &WindowsFrame) -> Result<()> {
        let handle = HANDLE(frame.handle.as_raw_handle());
        let length = frame.offset + frame.stride * (frame.height - 1) + frame.width * 4;
        // SAFETY: import bounded the pitch, offset, and dimensions. Map exactly
        // through the final row. UpdateSubresource copies the data before it
        // returns, and the destination has this frame's exact BGRA dimensions.
        unsafe {
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, length as usize);
            ensure!(!view.Value.is_null(), "invalid BGRA mapping");
            context.UpdateSubresource(
                &self.texture,
                0,
                None,
                view.Value.byte_add(frame.offset as usize),
                frame.stride,
                0,
            );
            UnmapViewOfFile(view)?;
        }
        Ok(())
    }

    fn copy_texture(
        &self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: &WindowsFrame,
    ) -> Result<()> {
        let device = device.cast::<ID3D11Device1>()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: frame owns the NT handle. The runtime verifies the shared
        // resource type and writes into a live D3D11 descriptor.
        let src: ID3D11Texture2D = unsafe {
            let src: ID3D11Texture2D =
                device.OpenSharedResource1(HANDLE(frame.handle.as_raw_handle()))?;
            src.GetDesc(&mut desc);
            src
        };
        let x = frame.offset % frame.stride / 4;
        let y = frame.offset / frame.stride;
        let region = D3D11_BOX {
            left: x,
            top: y,
            front: 0,
            right: x + frame.width,
            bottom: y + frame.height,
            back: 1,
        };
        ensure!(desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM && desc.SampleDesc.Count == 1);
        ensure!(region.right <= desc.Width && region.bottom <= desc.Height);
        let mutex = src.cast::<IDXGIKeyedMutex>()?;
        // SAFETY: both resources are on this device and the validated source
        // box fits the destination. AcquireSync may return *positive* timeout
        // or abandoned codes, which the generated Result wrapper treats as OK.
        // Only S_OK owns key zero. Never block the UI on a stalled producer.
        unsafe {
            let hr = (mutex.vtable().AcquireSync)(mutex.as_raw(), 0, 2);
            ensure!(hr.0 == 0, "DXGI acquire failed ({hr:?})");
            context.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, &src, 0, Some(&region));
            mutex.ReleaseSync(0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
