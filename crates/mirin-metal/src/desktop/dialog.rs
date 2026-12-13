//! Native prompts return immediately. The user can cancel a prompt while
//! the host keeps processing driver messages and drawing frames.

use std::path::{Path, PathBuf};

use sumi::{AsyncApp, PathPromptOptions};

use super::DesktopError;

fn path_string(path: PathBuf) -> Result<String, DesktopError> {
    path.into_os_string()
        .into_string()
        .map_err(|_| DesktopError::Failed)
}

pub(super) async fn open(
    directory: bool,
    multiple: bool,
    cx: &mut AsyncApp,
) -> Result<Option<Vec<String>>, DesktopError> {
    let paths = cx
        .update(|app| {
            app.prompt_for_paths(PathPromptOptions {
                directories: directory,
                files: !directory,
                multiple,
                prompt: None,
            })
        })
        .await
        .map_err(|_| DesktopError::Unavailable)?
        .map_err(|_| DesktopError::Failed)?;
    paths
        .map(|items| items.into_iter().map(path_string).collect())
        .transpose()
}

pub(super) async fn save(
    directory: String,
    name: String,
    cx: &mut AsyncApp,
) -> Result<Option<String>, DesktopError> {
    let path = cx
        .update(|app| app.prompt_for_new_path(Path::new(&directory), Some(&name)))
        .await
        .map_err(|_| DesktopError::Unavailable)?
        .map_err(|_| DesktopError::Failed)?;
    path.map(path_string).transpose()
}
