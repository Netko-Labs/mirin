// mirin: exercise both imports on Windows even on machines without a GPU.
use super::*;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use windows::Win32::{
    Foundation::{HMODULE, INVALID_HANDLE_VALUE},
    Graphics::{
        Direct3D::D3D_DRIVER_TYPE_WARP,
        Direct3D11::*,
        Dxgi::{DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIResource1},
    },
    System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, PAGE_READWRITE},
};

fn warp() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: WARP needs no adapter or module. Both COM outputs are live slots.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap()))
}

fn read_pixel(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    surface: &Surface,
) -> Result<u32> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    let mut copy = None;
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: the staging texture matches the source dimensions and format.
    // Map synchronizes the copy and the pixel is read before unmapping.
    unsafe {
        surface.texture.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        device.CreateTexture2D(&desc, None, Some(&mut copy))?;
        let copy = copy.unwrap();
        context.CopyResource(&copy, &surface.texture);
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let pixel = mapped.pData.cast::<u32>().read_unaligned();
        context.Unmap(&copy, 0);
        Ok(pixel)
    }
}

#[test]
fn mapped_bgra_crop_repaint_resize_and_retirement() -> Result<()> {
    let (device, context) = warp()?;
    let mut surfaces = Surfaces::default();
    // SAFETY: allocate 32 bytes, write pixel number five, and transfer the
    // newly created mapping handle to its sole owner.
    let handle = unsafe {
        let raw = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 32, None)?;
        let handle = OwnedHandle::from_raw_handle(raw.0);
        let view = MapViewOfFile(raw, FILE_MAP_WRITE, 0, 0, 32);
        ensure!(!view.Value.is_null());
        view.Value.cast::<u32>().add(5).write(0xff349ada);
        UnmapViewOfFile(view)?;
        handle
    };
    let mut frame = WindowsFrame {
        owner: Arc::new(()),
        sequence: 1,
        handle,
        dxgi: false,
        width: 2,
        height: 1,
        stride: 16,
        offset: 20,
    };
    let first = surfaces.import(&device, &context, &frame)?;
    assert_eq!(
        read_pixel(&device, &context, &surfaces.active[0])?,
        0xff349ada
    );
    let original = surfaces.active[0].texture.clone();
    assert_eq!(first, surfaces.import(&device, &context, &frame)?);
    frame.sequence += 1;
    surfaces.import(&device, &context, &frame)?;
    assert_eq!(surfaces.active[0].texture, original);
    frame.width = 3;
    frame.sequence += 1;
    surfaces.import(&device, &context, &frame)?;
    assert_ne!(surfaces.active[0].texture, original);
    for (offset, stride) in [(u32::MAX, 16), (1, 16), (8, 16), (0, 4), (0, 0)] {
        frame.offset = offset;
        frame.stride = stride;
        assert!(surfaces.import(&device, &context, &frame).is_err());
    }
    drop(frame);
    surfaces.retire();
    assert!(surfaces.view(first.texture_id.index).is_none());
    Ok(())
}

#[test]
fn shared_dxgi_copies_pixels_only_under_the_producers_key() -> Result<()> {
    let (producer, _) = warp()?;
    let (device, context) = warp()?;
    let mut surfaces = Surfaces::default();
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 2,
        Height: 1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
        MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX).0
            as u32,
        ..Default::default()
    };
    let pixels = [0xff000000_u32, 0xff97361c];
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixels.as_ptr().cast(),
        SysMemPitch: 8,
        SysMemSlicePitch: 0,
    };
    let mut src = None;
    // SAFETY: two BGRA pixels back the only subresource during creation.
    unsafe { producer.CreateTexture2D(&desc, Some(&data), Some(&mut src))? };
    let src = src.unwrap();
    let resource = src.cast::<IDXGIResource1>()?;
    let mutex = src.cast::<IDXGIKeyedMutex>()?;
    // SAFETY: the shared NT handle is new and transferred to a single owner.
    let handle = unsafe {
        let raw = resource.CreateSharedHandle(
            None,
            DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
            None,
        )?;
        OwnedHandle::from_raw_handle(raw.0)
    };
    let frame = WindowsFrame {
        owner: Arc::new(()),
        sequence: 1,
        handle,
        dxgi: true,
        width: 1,
        height: 1,
        stride: 8,
        offset: 4,
    };
    // SAFETY: the newly created keyed mutex starts at zero. The first import
    // must time out and leave ownership with this producer.
    unsafe {
        assert_eq!((mutex.vtable().AcquireSync)(mutex.as_raw(), 0, 10).0, 0);
        assert!(surfaces.import(&device, &context, &frame).is_err());
        mutex.ReleaseSync(0)?;
    }
    surfaces.import(&device, &context, &frame)?;
    assert_eq!(
        read_pixel(&device, &context, &surfaces.active[0])?,
        pixels[1]
    );
    Ok(())
}
