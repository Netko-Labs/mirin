//! Launch the system selection UI without giving it the host's stdio.
//! No request ever falls back to a noninteractive screen capture.
use std::{
    fs::{self, Permissions},
    io::Read,
    os::unix::fs::PermissionsExt,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use super::{wire::valid_path, DesktopError};
use crate::window::RootView;
use sumi::{AsyncApp, WindowHandle};

struct Picker(Child);

impl Drop for Picker {
    fn drop(&mut self) {
        // A dropped future or deadline must not leave the selection UI running.
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn destination() -> std::io::Result<tempfile::TempDir> {
    tempfile::Builder::new()
        .prefix("mirin-capture-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir()
}

pub(super) async fn capture(
    _window: Option<WindowHandle<RootView>>,
    cx: &mut AsyncApp,
) -> Result<Option<String>, DesktopError> {
    let dir = destination().map_err(|_| DesktopError::Failed)?;
    let log = tempfile::tempfile().map_err(|_| DesktopError::Failed)?;
    let stderr = log.try_clone().map_err(|_| DesktopError::Failed)?;
    let child = Command::new("/usr/sbin/screencapture")
        .args(["-i", "-t", "png"])
        .arg(dir.path().join("capture.png"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .spawn()
        .map_err(|_| DesktopError::Unavailable)?;
    let mut picker = Picker(child);
    let start = Instant::now();
    let status = loop {
        if let Some(status) = picker.0.try_wait().map_err(|_| DesktopError::Failed)? {
            break status;
        }
        if start.elapsed() >= Duration::from_secs(14 * 60) {
            return Err(DesktopError::Failed);
        }
        cx.background_executor()
            .timer(Duration::from_millis(80))
            .await;
    };
    let silent = log.metadata().is_ok_and(|info| info.len() == 0);
    finish(dir, status.code(), silent)
}

fn finish(
    dir: tempfile::TempDir,
    code: Option<i32>,
    silent: bool,
) -> Result<Option<String>, DesktopError> {
    let path = dir.path().join("capture.png");
    match path.symlink_metadata() {
        // Escape or a selection diverted to the clipboard produces no file.
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && silent
                && matches!(code, Some(0 | 1)) =>
        {
            return Ok(None)
        }
        Ok(info) if info.is_file() && code == Some(0) => {}
        _ => return Err(DesktopError::Failed),
    }
    let mut header = [0; 8];
    fs::File::open(&path)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|_| DesktopError::Failed)?;
    let path = path.to_str().ok_or(DesktopError::Failed)?;
    if !valid_path(path) || header != *b"\x89PNG\r\n\x1a\n" {
        return Err(DesktopError::Failed);
    }
    let _ = dir.keep();
    Ok(Some(path.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_and_failures_remove_private_output() {
        for (code, silent, cancel) in [
            (Some(1), true, true),
            (Some(0), true, true),
            (Some(1), false, false),
            (None, true, false),
        ] {
            let dir = destination().unwrap();
            let path = dir.path().to_owned();
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
            let result = finish(dir, code, silent);
            assert_eq!(
                result,
                if cancel {
                    Ok(None)
                } else {
                    Err(DesktopError::Failed)
                }
            );
            assert!(!path.exists());
        }
    }

    #[test]
    fn only_keep_the_selected_png_after_success() {
        for (bytes, code, ok) in [
            (b"not a png".as_slice(), 0, false),
            (b"\x89PNG\r\n\x1a\n".as_slice(), 1, false),
            (b"\x89PNG\r\n\x1a\n".as_slice(), 0, true),
        ] {
            let dir = destination().unwrap();
            let path = dir.path().join("capture.png");
            fs::write(&path, bytes).unwrap();
            let result = finish(dir, Some(code), true);
            if ok {
                assert_eq!(result.unwrap().as_deref(), path.to_str());
                fs::remove_file(&path).unwrap();
                fs::remove_dir(path.parent().unwrap()).unwrap();
            } else {
                assert_eq!(result, Err(DesktopError::Failed));
                assert!(!path.exists());
            }
        }
    }
}
