//! Prompts take ownership of their window handle, never a UI borrow.
#[cfg(not(target_os = "linux"))]
use super::dialog;
#[cfg(target_os = "linux")]
use super::linux;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use super::screenshot;
use super::{valid_path, DesktopError, Operation, Payload};
use crate::window::RootView;
use sumi::{AsyncApp, WindowHandle};

pub(super) async fn run(
    op: Operation,
    window: Option<WindowHandle<RootView>>,
    cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    match op {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Operation::CaptureScreenshot {} => screenshot::capture(window, cx).await.map(Payload::Text),
        Operation::Confirm { message, detail } => {
            let choice = window
                .ok_or(DesktopError::Unavailable)?
                .update(cx, |_, window, app| {
                    window.prompt(
                        sumi::PromptLevel::Info,
                        &message,
                        (!detail.is_empty()).then_some(detail.as_str()),
                        &["OK", "Cancel"],
                        app,
                    )
                })
                .map_err(|_| DesktopError::Unavailable)?;
            Ok(Payload::Flag(matches!(choice.await, Ok(0))))
        }
        Operation::OpenDialog {
            directory,
            multiple,
        } => open(directory, multiple, window, cx).await,
        Operation::SaveDialog { directory, name } => save(directory, name, window, cx).await,
        _ => Err(DesktopError::Invalid),
    }
}

async fn open(
    directory: bool,
    multiple: bool,
    _window: Option<WindowHandle<RootView>>,
    _cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    #[cfg(target_os = "linux")]
    let paths = linux::open(directory, multiple, linux::parent(_window, _cx)?).await?;
    #[cfg(not(target_os = "linux"))]
    let paths = dialog::open(directory, multiple, _cx).await?;
    if let Some(items) = &paths {
        if items.is_empty()
            || (!multiple && items.len() != 1)
            || items.iter().any(|s| !valid_path(s))
        {
            return Err(DesktopError::Failed);
        }
    }
    Ok(Payload::Paths(paths))
}

async fn save(
    directory: String,
    name: String,
    _window: Option<WindowHandle<RootView>>,
    _cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    #[cfg(target_os = "linux")]
    let path = linux::save(directory, name, linux::parent(_window, _cx)?).await?;
    #[cfg(not(target_os = "linux"))]
    let path = dialog::save(directory, name, _cx).await?;
    if path.as_deref().is_some_and(|s| !valid_path(s)) {
        return Err(DesktopError::Failed);
    }
    Ok(Payload::Text(path))
}
