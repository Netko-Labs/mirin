//! XDG desktop portals. All requests are async on sumi's foreground executor.

use std::sync::atomic::{AtomicU64, Ordering};

use ashpd::desktop::{
    file_chooser::SelectedFiles,
    notification::{Notification, NotificationProxy},
    ResponseError,
};
use ashpd::WindowIdentifier;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{AsyncApp, WindowHandle};
use url::Url;

use super::DesktopError;
use crate::window::RootView;

/// Use the requesting X11 window. A Wayland parent would need an exported
/// xdg-foreign handle. The portal accepts an unparented request there.
pub(super) fn parent(
    window: Option<WindowHandle<RootView>>,
    cx: &mut AsyncApp,
) -> Result<Option<WindowIdentifier>, DesktopError> {
    window
        .ok_or(DesktopError::Unavailable)?
        .update(cx, |_, window, _| {
            let handle = HasWindowHandle::window_handle(window).ok()?;
            match handle.as_raw() {
                RawWindowHandle::Xcb(id) => {
                    Some(WindowIdentifier::from_xid(id.window.get().into()))
                }
                RawWindowHandle::Xlib(id) => Some(WindowIdentifier::from_xid(id.window)),
                _ => None,
            }
        })
        .map_err(|_| DesktopError::Unavailable)
}

pub(super) async fn open(
    directory: bool,
    multiple: bool,
    parent: Option<WindowIdentifier>,
) -> Result<Option<Vec<String>>, DesktopError> {
    let result = SelectedFiles::open_file()
        .identifier(parent)
        .title(if directory { "Choose folder" } else { "Open" })
        .directory(directory)
        .multiple(multiple)
        .send()
        .await
        .and_then(|request| request.response());
    selection(result, multiple)
}

pub(super) async fn save(
    directory: String,
    name: String,
    parent: Option<WindowIdentifier>,
) -> Result<Option<String>, DesktopError> {
    let result = SelectedFiles::save_file()
        .identifier(parent)
        .title("Save as")
        .current_name(name.as_str())
        .current_folder(directory)
        .map_err(|_| DesktopError::Invalid)?
        .send()
        .await
        .and_then(|request| request.response());
    Ok(selection(result, false)?.and_then(|mut files| files.pop()))
}

fn selection(
    result: Result<SelectedFiles, ashpd::Error>,
    multiple: bool,
) -> Result<Option<Vec<String>>, DesktopError> {
    let selected = match result {
        Ok(files) => files,
        Err(ashpd::Error::Response(ResponseError::Cancelled))
        | Err(ashpd::Error::Portal(ashpd::PortalError::Cancelled(_))) => return Ok(None),
        Err(error) => return Err(portal_error(error)),
    };
    let uris = selected.uris();
    if uris.is_empty() || (!multiple && uris.len() != 1) {
        return Err(DesktopError::Failed);
    }
    uris.iter()
        .map(|uri| local_path(uri.as_str()))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

// A portal can return a remote URI. Never turn it into a different local file,
// or replace invalid bytes in a filename the app might overwrite.
pub(super) fn local_path(uri: &str) -> Result<String, DesktopError> {
    if !uri.starts_with("file:/") || uri.contains(['\\', '\n', '\r', '\t']) {
        return Err(DesktopError::Failed);
    }
    let url = Url::parse(uri).map_err(|_| DesktopError::Failed)?;
    if url.host_str().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err(DesktopError::Failed);
    }
    let path = url.to_file_path().map_err(|_| DesktopError::Failed)?;
    path.to_str()
        .filter(|value| path.is_absolute() && !value.contains('\0'))
        .map(String::from)
        .ok_or(DesktopError::Failed)
}

pub(super) fn portal_error(error: ashpd::Error) -> DesktopError {
    match error {
        ashpd::Error::PortalNotFound(_) | ashpd::Error::RequiresVersion(..) => {
            DesktopError::Unsupported
        }
        ashpd::Error::Zbus(_) | ashpd::Error::NoResponse => DesktopError::Unavailable,
        _ => DesktopError::Failed,
    }
}

pub(super) async fn notify(title: String, body: String) -> Result<(), DesktopError> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = format!(
        "mirin-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let proxy = NotificationProxy::new().await.map_err(portal_error)?;
    proxy
        .add_notification(&id, Notification::new(&title).body(body.as_str()))
        .await
        .map_err(portal_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_paths_are_local_and_lossless() {
        assert_eq!(
            local_path("file:///tmp/%23caf%C3%A9%20one").ok().as_deref(),
            Some("/tmp/#café one")
        );
        for invalid in [
            "file:relative",
            "file://server/dir",
            "https://example.org",
            "file:///a%00",
            "file:///a%FF",
            "file:///a#other",
            "file:///a?other",
        ] {
            assert!(local_path(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn cancellation_is_distinct_from_failure() {
        let cancelled = ashpd::Error::Response(ResponseError::Cancelled);
        assert!(matches!(selection(Err(cancelled), false), Ok(None)));
        assert!(matches!(
            selection(Err(ashpd::Error::NoResponse), false),
            Err(DesktopError::Unavailable)
        ));
    }
}
