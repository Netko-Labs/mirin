//! Linux screenshots always ask for an interactive portal request.

use ashpd::desktop::{
    screenshot::{ScreenshotOptions, ScreenshotProxy},
    ResponseError,
};
use sumi::{AsyncApp, WindowHandle};

use super::{
    linux::{local_path, parent, portal_error},
    wire::valid_path,
    DesktopError,
};
use crate::window::RootView;

pub(super) async fn capture(
    window: Option<WindowHandle<RootView>>,
    cx: &mut AsyncApp,
) -> Result<Option<String>, DesktopError> {
    let identifier = match window {
        Some(_) => parent(window, cx)?,
        None => None,
    };
    let proxy = ScreenshotProxy::new().await.map_err(portal_error)?;
    // Version 1 predates the interactive chooser hint.
    if proxy.version() < 2 {
        return Err(DesktopError::Unsupported);
    }
    let options = ScreenshotOptions::default()
        .set_interactive(true)
        .set_modal(true);
    match proxy
        .screenshot(identifier.as_ref(), options)
        .await
        .and_then(|request| request.response())
    {
        Ok(photo) => {
            let path = local_path(photo.uri().as_str())?;
            if !valid_path(&path) {
                return Err(DesktopError::Failed);
            }
            Ok(Some(path))
        }
        Err(ashpd::Error::Response(ResponseError::Cancelled))
        | Err(ashpd::Error::Portal(ashpd::PortalError::Cancelled(_))) => Ok(None),
        Err(error) => Err(portal_error(error)),
    }
}
