//! An acknowledgement means the host submitted the OS notification.
//! The user or operating system can still suppress its delivery.

use super::DesktopError;
use sumi::AsyncApp;

#[cfg(target_os = "linux")]
pub(super) async fn send(
    _id: u64,
    title: String,
    body: String,
    _cx: &mut AsyncApp,
) -> Result<(), DesktopError> {
    super::linux::notify(title, body).await
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn send(
    id: u64,
    title: String,
    body: String,
    cx: &mut AsyncApp,
) -> Result<(), DesktopError> {
    cx.update(|app| {
        // AppKit cannot submit notifications for a command-line executable.
        #[cfg(target_os = "macos")]
        if !app
            .app_path()
            .is_ok_and(|p| p.extension().is_some_and(|ext| ext == "app"))
        {
            return Err(DesktopError::Unsupported);
        }
        #[cfg(target_os = "windows")]
        {
            let identity =
                std::env::var("MIRIN_METAL_APP_ID").map_err(|_| DesktopError::Unavailable)?;
            let name = std::env::var(crate::APP_NAME_VAR).unwrap_or_else(|_| identity.clone());
            if !valid_identity(&identity, &name) {
                return Err(DesktopError::Invalid);
            }
            app.set_app_identity(&identity, &name);
        }
        app.show_system_notification(sumi::SystemNotification {
            tag: format!("mirin-{}-{id}", std::process::id()).into(),
            title: title.into(),
            body: body.into(),
            actions: Vec::new(),
        });
        Ok(())
    })
}

// sumi uses the application identity as an AppUserModelID registry key
// component on Windows. It must be one identifier and fit in 128 characters.
#[cfg(any(target_os = "windows", test))]
fn valid_identity(id: &str, name: &str) -> bool {
    id.len() <= 128
        && id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        && !name.trim().is_empty()
        && !name.contains(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_identity_is_a_single_registry_key_component() {
        assert!(valid_identity("com.example.My-Editor", "Éditeur"));
        for bad in [
            "",
            "app..example",
            "a/b",
            r"app\other",
            "app\u{0}",
            "app with space",
            &"a".repeat(129),
        ] {
            assert!(!valid_identity(bad, "App"), "{bad:?}");
        }
        assert!(!valid_identity("com.example.App", " "));
    }
}
