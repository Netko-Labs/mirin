//! mirin: whether the machine has a GPU that Vulkan draws on, not only a DRM
//! render node. A cloud VM's virtio-gpu exports one without 3D, and a
//! display-only driver (vgem, ...) can too: there the Vulkan loader hands
//! out lavapipe, which is what painting by the processor (`painter.rs`) is for.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;

/// Kernel drivers that a Vulkan driver (Mesa's, or NVIDIA's) draws on.
/// virtio_gpu is apart: only with Venus (`has_venus`).
const DRAWS: &[&str] = &[
    "amdgpu",
    "i915",
    "xe",
    "nouveau",
    "nvidia-drm",
    "msm",
    "panfrost",
    "panthor",
    "v3d",
    "asahi",
    "powervr",
];

/// `DRM_IOCTL_VERSION`, `DRM_IOCTL_VIRTGPU_GETPARAM` (from `drm.h` and
/// `virtgpu_drm.h`, x86_64 and aarch64 alike).
const DRM_IOCTL_VERSION: u64 = 0xc040_6400;
const DRM_IOCTL_VIRTGPU_GETPARAM: u64 = 0xc010_6443;

/// What Mesa's Venus asks of the kernel (`vn_renderer_virtgpu.c`):
/// 3D_FEATURES, CAPSET_QUERY_FIX, RESOURCE_BLOB, CONTEXT_INIT, then the
/// Venus capset among SUPPORTED_CAPSET_IDs.
const VENUS_NEEDS: [u64; 4] = [1, 2, 3, 6];
const SUPPORTED_CAPSET_IDS: u64 = 7;
const CAPSET_VENUS: u64 = 4;

#[repr(C)]
struct DrmVersion {
    major: i32,
    minor: i32,
    patch: i32,
    name_len: usize,
    name: *mut u8,
    date_len: usize,
    date: *mut u8,
    desc_len: usize,
    desc: *mut u8,
}

#[repr(C)]
struct VirtgpuGetparam {
    param: u64,
    value: u64,
}

/// Whether a render node in `/dev/dri` is one Vulkan draws on.
pub(super) fn has_gpu() -> bool {
    has_gpu_in(Path::new("/dev/dri"), node_draws)
}

/// Any render node in `dir`, not only the first or the compositor's.
fn has_gpu_in(dir: &Path, draws: impl Fn(&Path) -> bool) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_name().to_string_lossy().starts_with("renderD") && draws(&entry.path())
    })
}

fn node_draws(path: &Path) -> bool {
    let Ok(file) = File::options().read(true).write(true).open(path) else {
        return false;
    };
    driver_of(&file).is_some_and(|driver| draws(&driver, || has_venus(&file)))
}

fn draws(driver: &str, has_venus: impl FnOnce() -> bool) -> bool {
    match driver {
        "virtio_gpu" => has_venus(),
        driver => DRAWS.contains(&driver),
    }
}

/// The node's kernel driver, or nothing where it is not DRM.
fn driver_of(file: &File) -> Option<String> {
    let mut name = [0u8; 32];
    let mut version = DrmVersion {
        major: 0,
        minor: 0,
        patch: 0,
        name_len: name.len(),
        name: name.as_mut_ptr(),
        date_len: 0,
        date: std::ptr::null_mut(),
        desc_len: 0,
        desc: std::ptr::null_mut(),
    };
    // SAFETY: DRM_IOCTL_VERSION writes at most `name_len` bytes to `name`,
    // which lives through the call, and none to the empty date and desc.
    let failed = unsafe { libc::ioctl(file.as_raw_fd(), DRM_IOCTL_VERSION as _, &mut version) };
    if failed != 0 {
        return None;
    }
    let len = version.name_len.min(name.len());
    Some(String::from_utf8_lossy(&name[..len]).into_owned())
}

fn has_venus(file: &File) -> bool {
    venus_in(|param| {
        let mut value = 0u64;
        let mut ask = VirtgpuGetparam {
            param,
            value: &mut value as *mut u64 as u64,
        };
        // SAFETY: the kernel writes one u64 to `value`, which outlives the call.
        let failed =
            unsafe { libc::ioctl(file.as_raw_fd(), DRM_IOCTL_VIRTGPU_GETPARAM as _, &mut ask) };
        (failed == 0).then_some(value)
    })
}

fn venus_in(param: impl Fn(u64) -> Option<u64>) -> bool {
    VENUS_NEEDS
        .iter()
        .all(|&need| param(need).is_some_and(|value| value != 0))
        && param(SUPPORTED_CAPSET_IDS).is_some_and(|ids| ids & (1 << CAPSET_VENUS) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn real_gpus_draw_and_display_only_drivers_do_not() {
        for driver in [
            "amdgpu",
            "i915",
            "xe",
            "nouveau",
            "nvidia-drm",
            "msm",
            "asahi",
        ] {
            assert!(draws(driver, || false), "{driver}");
        }
        for driver in [
            "vgem",
            "vkms",
            "simpledrm",
            "vmwgfx",
            "qxl",
            "bochs-drm",
            "",
        ] {
            assert!(!draws(driver, || true), "{driver}");
        }
    }

    #[test]
    fn virtio_gpu_draws_only_with_venus() {
        assert!(!draws("virtio_gpu", || false));
        assert!(draws("virtio_gpu", || true));
        let all = |param| {
            Some(if param == SUPPORTED_CAPSET_IDS {
                1 << CAPSET_VENUS | 2
            } else {
                1
            })
        };
        assert!(venus_in(all));
        // virgl alone (capset 1, 2), as with `-device virtio-vga-gl`.
        assert!(!venus_in(|param| Some(if param == SUPPORTED_CAPSET_IDS {
            6
        } else {
            1
        })));
        // 2D only: every 3D parameter 0, or an old kernel that refuses them.
        assert!(!venus_in(|_| Some(0)));
        assert!(!venus_in(|_| None));
        assert!(!venus_in(
            |param| (param != 6).then_some(all(param).unwrap_or(0))
        ));
    }

    /// A `/dev/dri` of `nodes`, each made a plain file.
    struct Dri(PathBuf);

    impl Dri {
        fn new(name: &str, nodes: &[&str]) -> Self {
            let dir = std::env::temp_dir().join(format!("sumi-dri-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            for node in nodes {
                std::fs::write(dir.join(node), node).unwrap();
            }
            Self(dir)
        }

        /// Whether it has a GPU, each node's driver as `drivers` names it
        /// (`virtio_gpu+venus` for one with Venus).
        fn has_gpu(&self, drivers: &[(&str, &str)]) -> bool {
            has_gpu_in(&self.0, |path| {
                let node = std::fs::read_to_string(path).unwrap();
                let Some((_, named)) = drivers.iter().find(|(at, _)| *at == node) else {
                    return false;
                };
                let (driver, venus) = named.split_once('+').unwrap_or((named, ""));
                draws(driver, || venus == "venus")
            })
        }
    }

    impl Drop for Dri {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn the_machine_has_a_gpu_where_any_render_node_draws() {
        let none = Dri::new("none", &[]);
        assert!(!none.has_gpu(&[]));
        assert!(!has_gpu_in(&none.0.join("missing"), |_| true));

        let cloud = Dri::new("cloud", &["card0", "renderD128"]);
        assert!(!cloud.has_gpu(&[("renderD128", "virtio_gpu"), ("card0", "amdgpu")]));

        let venus = Dri::new("venus", &["card0", "renderD128"]);
        assert!(venus.has_gpu(&[("renderD128", "virtio_gpu+venus")]));

        // The compositor scans out on a display-only card; the GPU is another.
        let elsewhere = Dri::new("elsewhere", &["card0", "card1", "renderD128", "renderD129"]);
        let drivers = [
            ("renderD128", "vgem"),
            ("renderD129", "amdgpu"),
            ("card0", "simpledrm"),
        ];
        assert!(elsewhere.has_gpu(&drivers));

        let several = Dri::new("several", &["renderD128", "renderD129"]);
        assert!(several.has_gpu(&[("renderD128", "amdgpu"), ("renderD129", "nvidia-drm")]));
        assert!(!several.has_gpu(&[("renderD128", "vgem"), ("renderD129", "virtio_gpu")]));
    }

    #[test]
    fn a_node_that_is_not_drm_is_not_a_gpu() {
        assert!(!node_draws(Path::new("/dev/null")));
        assert!(!node_draws(Path::new("/dev/dri/renderD-nothing-here")));
    }
}
