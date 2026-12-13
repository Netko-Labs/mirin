//! Win32 uses global physical pixels for the outer frame. Convert to and
//! from logical pixels relative to the requested monitor, including its DPI.
use super::{Action, DesktopError, Frame, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GetWindowRect, IsIconic, SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, USER_DEFAULT_SCREEN_DPI,
        },
    },
};

fn handle(window: &sumi::Window) -> Result<HWND, DesktopError> {
    let raw = HasWindowHandle::window_handle(window).map_err(|_| DesktopError::Unavailable)?;
    let RawWindowHandle::Win32(handle) = raw.as_raw() else {
        return Err(DesktopError::Unsupported);
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    // SAFETY: This host owns the live HWND on the current UI thread.
    if unsafe { IsIconic(hwnd) }.as_bool() {
        return Err(DesktopError::Unavailable);
    }
    Ok(hwnd)
}

struct Monitor {
    left: i32,
    top: i32,
    scale: f64,
}

impl Monitor {
    fn lookup(id: u64) -> Result<Self, DesktopError> {
        // sumi's WindowsDisplay uses the HMONITOR value as its display ID.
        let handle = HMONITOR(usize::try_from(id).map_err(|_| DesktopError::Invalid)? as *mut _);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: The host selected this ID from its display list. Win32
        // checks the monitor handle and fills a sized MONITORINFO.
        if !unsafe { GetMonitorInfoW(handle, &mut info) }.as_bool() {
            return Err(DesktopError::Unavailable);
        }
        let (mut x, mut y) = (0, 0);
        // SAFETY: Both outputs are distinct writable integers. Use the same
        // effective DPI lookup as sumi's WindowsDisplay.
        unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) }
            .map_err(|_| DesktopError::Unavailable)?;
        if x == 0 || x != y {
            return Err(DesktopError::Unavailable);
        }
        Ok(Self {
            left: info.rcMonitor.left,
            top: info.rcMonitor.top,
            scale: f64::from(x) / f64::from(USER_DEFAULT_SCREEN_DPI),
        })
    }

    fn logical(&self, frame: RECT) -> Result<Rect, DesktopError> {
        if frame.left >= frame.right || frame.top >= frame.bottom {
            return Err(DesktopError::Unavailable);
        }
        let distance = |a, b| ((f64::from(a) - f64::from(b)) / self.scale) as f32;
        Ok(Rect {
            x: distance(frame.left, self.left),
            y: distance(frame.top, self.top),
            width: distance(frame.right, frame.left),
            height: distance(frame.bottom, frame.top),
        })
    }

    fn physical(&self, bounds: &Rect) -> Result<[i32; 4], DesktopError> {
        let pixel = |origin: i32, value: f32| {
            let n = f64::from(origin) + (f64::from(value) * self.scale).round();
            if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&n) {
                return Err(DesktopError::Invalid);
            }
            Ok(n as i32)
        };
        let x = pixel(self.left, bounds.x)?;
        let y = pixel(self.top, bounds.y)?;
        let width = pixel(0, bounds.width)?;
        let height = pixel(0, bounds.height)?;
        if width <= 0
            || height <= 0
            || x.checked_add(width).is_none()
            || y.checked_add(height).is_none()
        {
            return Err(DesktopError::Invalid);
        }
        Ok([x, y, width, height])
    }
}

pub(super) fn read(window: &sumi::Window, _display_id: u64) -> Result<Frame, DesktopError> {
    let hwnd = handle(window)?;
    // sumi defers display-change notifications. Query the current monitor
    // directly so a read immediately after a move uses the target DPI.
    // SAFETY: hwnd belongs to this window on the host UI thread.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_invalid() {
        return Err(DesktopError::Unavailable);
    }
    let display_id = monitor.0 as u64;
    let mut rect = RECT::default();
    // SAFETY: The window is live and rect is a writable output.
    unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(|_| DesktopError::Failed)?;
    Ok(Frame {
        display_id,
        bounds: Monitor::lookup(display_id)?.logical(rect)?,
    })
}

pub(super) fn place(window: &sumi::Window, frame: Frame) -> Result<Action, DesktopError> {
    let hwnd = handle(window)?;
    let [x, y, width, height] = Monitor::lookup(frame.display_id)?.physical(&frame.bounds)?;
    Ok(Box::new(move || {
        let apply = || {
            // SAFETY: The action runs immediately on this HWND's UI thread
            // after releasing the sumi borrow. Moving may send WM_SIZE inline.
            unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                )
            }
            .map_err(|_| DesktopError::Failed)
        };
        // SAFETY: The action uses the host's HWND on its owning thread.
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            return Err(DesktopError::Unavailable);
        }
        apply()?;
        // sumi applies the OS-suggested rectangle in WM_DPICHANGED. Reapply
        // the requested target geometry once after crossing a DPI boundary.
        // SAFETY: GetDpiForWindow returns zero if the window closed.
        let new_dpi = unsafe { GetDpiForWindow(hwnd) };
        if new_dpi == 0 {
            return Err(DesktopError::Unavailable);
        }
        if dpi != new_dpi {
            apply()?;
        }
        Ok(())
    }))
}

pub(super) fn always_on_top(window: &sumi::Window, enabled: bool) -> Result<Action, DesktopError> {
    let hwnd = handle(window)?;
    let order = if enabled {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    Ok(Box::new(move || {
        // SAFETY: The host invokes this action on the HWND's owning thread
        // with no active window borrow. Only this window's Z order changes.
        unsafe {
            SetWindowPos(
                hwnd,
                Some(order),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            )
        }
        .map_err(|_| DesktopError::Failed)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_and_logical_frames_round_trip_on_an_offset_display() {
        let monitor = Monitor {
            left: -2560,
            top: -240,
            scale: 1.5,
        };
        let frame = RECT {
            left: -2499,
            top: -190,
            right: -1599,
            bottom: 410,
        };
        let logical = monitor.logical(frame).unwrap();
        assert_eq!(logical.width, 600.0);
        assert_eq!(logical.height, 400.0);
        assert_eq!(monitor.physical(&logical).unwrap(), [-2499, -190, 900, 600]);
    }

    #[test]
    fn target_monitor_sets_the_new_scale_and_origin() {
        let monitor = Monitor {
            left: 1920,
            top: 120,
            scale: 1.25,
        };
        let mut bounds = Rect {
            x: 24.0,
            y: 40.0,
            width: 800.0,
            height: 600.0,
        };
        assert_eq!(monitor.physical(&bounds).unwrap(), [1950, 170, 1000, 750]);
        bounds.width = f32::MAX;
        assert_eq!(monitor.physical(&bounds), Err(DesktopError::Invalid));
        assert!(monitor.logical(RECT::default()).is_err());
    }
}
