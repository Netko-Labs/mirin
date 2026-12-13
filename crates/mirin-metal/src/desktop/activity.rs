//! Time since the last user input in this desktop session. The driver
//! samples only while a listener is active. Never install an input hook.
use super::DesktopError;

#[cfg(target_os = "macos")]
pub(super) fn seconds() -> Result<u32, DesktopError> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(source: i32, event: u32) -> f64;
    }
    // SAFETY: kCGEventSourceStateCombinedSessionState and kCGAnyInputEventType
    // are scalar constants. The query takes no pointers and retains no state.
    let elapsed = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
    if elapsed.is_finite() && elapsed >= 0.0 {
        Ok(elapsed as u32)
    } else {
        Err(DesktopError::Unavailable)
    }
}

#[cfg(target_os = "windows")]
pub(super) fn seconds() -> Result<u32, DesktopError> {
    use windows::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut input = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: input is writable for the call and declares the required size.
    // Both timestamps are milliseconds on the same wrapping 32-bit clock.
    unsafe {
        if !GetLastInputInfo(&mut input).as_bool() {
            return Err(DesktopError::Unavailable);
        }
        Ok(GetTickCount().wrapping_sub(input.dwTime) / 1000)
    }
}

#[cfg(target_os = "linux")]
pub(super) fn seconds() -> Result<u32, DesktopError> {
    use x11rb::{connection::Connection, protocol::screensaver::ConnectionExt};
    // XWayland sees only events delivered to X11 clients.
    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_none() {
        return Err(DesktopError::Unsupported);
    }
    let (conn, index) = x11rb::connect(None).map_err(|_| DesktopError::Unavailable)?;
    let root = conn
        .setup()
        .roots
        .get(index)
        .ok_or(DesktopError::Unavailable)?
        .root;
    let reply = conn
        .screensaver_query_info(root)
        .map_err(|_| DesktopError::Unsupported)?
        .reply()
        .map_err(|_| DesktopError::Unavailable)?;
    Ok(reply.ms_since_user_input / 1000)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub(super) fn seconds() -> Result<u32, DesktopError> {
    Err(DesktopError::Unsupported)
}
