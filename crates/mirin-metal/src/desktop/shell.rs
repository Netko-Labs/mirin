//! Open validated paths and links. On Linux use the portal directly so an
//! external launcher cannot inherit the host's stdio protocol pipes.

use super::DesktopError;
use sumi::AsyncApp;

#[cfg(not(target_os = "linux"))]
pub(super) async fn external(url: String, cx: &mut AsyncApp) -> Result<(), DesktopError> {
    cx.update(|app| app.open_url(&url));
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn path(
    path: String,
    reveal: bool,
    cx: &mut AsyncApp,
) -> Result<(), DesktopError> {
    let path = std::path::Path::new(&path);
    cx.update(|app| {
        if reveal {
            app.reveal_path(path);
        } else {
            app.open_with_system(path);
        }
    });
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) async fn external(url: String, _cx: &mut AsyncApp) -> Result<(), DesktopError> {
    let uri = ashpd::Uri::parse(&url).map_err(|_| DesktopError::Invalid)?;
    ashpd::desktop::open_uri::OpenFileRequest::default()
        .send_uri(&uri)
        .await
        .and_then(|request| request.response())
        .map_err(super::linux::portal_error)
}

#[cfg(target_os = "linux")]
pub(super) async fn path(
    path: String,
    reveal: bool,
    cx: &mut AsyncApp,
) -> Result<(), DesktopError> {
    use ashpd::desktop::open_uri::{OpenDirectoryRequest, OpenFileRequest};
    use rustix::fs::{open, Mode, OFlags};

    // A network mount can stall. Avoid blocking the foreground executor
    // or waiting for a writer if the supplied path names a FIFO.
    let fd = cx
        .background_executor()
        .spawn(async move {
            open(
                path,
                OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY,
                Mode::empty(),
            )
        })
        .await
        .map_err(|_| DesktopError::Failed)?;
    let response = if reveal {
        OpenDirectoryRequest::default().send(&fd).await
    } else {
        OpenFileRequest::default().send_file(&fd).await
    };
    response
        .and_then(|request| request.response())
        .map_err(super::linux::portal_error)
}
