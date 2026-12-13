//! An acknowledgement means the host submitted the OS notification.
//! The user or operating system can still suppress its delivery.

use std::sync::{mpsc::Sender, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use sumi::AsyncApp;

use super::{wire::MAX_ID, DesktopError};
use crate::{EventKind, NativeUiEvent};

#[derive(Clone, Default)]
pub(super) struct Notifications {
    #[cfg(target_os = "linux")]
    listening: std::rc::Rc<futures::lock::Mutex<bool>>,
    #[cfg(not(target_os = "linux"))]
    listening: std::rc::Rc<std::cell::Cell<bool>>,
}

// A notification can outlive the process and its PID can be reused.
fn prefix() -> &'static str {
    static PREFIX: OnceLock<String> = OnceLock::new();
    PREFIX.get_or_init(|| {
        let start = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("mirin-{}-{start}-", std::process::id())
    })
}

fn activated(tag: &str, events: &Sender<NativeUiEvent>) {
    let Some(id) = tag
        .strip_prefix(prefix())
        .and_then(|s| s.parse::<u64>().ok())
    else {
        return;
    };
    if (1..=MAX_ID).contains(&id) {
        let _ = events.send(NativeUiEvent {
            node_id: "root".into(),
            kind: EventKind::Notification { id },
            bounds: None,
        });
    }
}

impl Notifications {
    #[cfg(target_os = "linux")]
    pub(super) async fn send(
        self,
        id: u64,
        title: String,
        body: String,
        events: Option<Sender<NativeUiEvent>>,
        cx: &mut AsyncApp,
    ) -> Result<(), DesktopError> {
        use super::linux::portal_error;
        use ashpd::desktop::notification::{Notification, NotificationProxy};
        use futures::StreamExt;
        let proxy = std::rc::Rc::new(NotificationProxy::new().await.map_err(portal_error)?);
        let mut notification = Notification::new(&title).body(body.as_str());
        if let Some(events) = events {
            notification = notification.default_action("open");
            // Subscribe before publishing the first actionable notification.
            // All requests share the portal session bus and one signal reader.
            let mut listening = self.listening.lock().await;
            if !*listening {
                let (ready, started) = futures::channel::oneshot::channel();
                let active = self.listening.clone();
                let reader = proxy.clone();
                cx.spawn(async move |_| {
                    let mut actions = match reader.receive_action_invoked().await {
                        Ok(actions) => actions,
                        Err(error) => {
                            let _ = ready.send(Err(portal_error(error)));
                            return;
                        }
                    };
                    if ready.send(Ok(())).is_err() {
                        return;
                    }
                    while let Some(action) = actions.next().await {
                        if action.name() == "open" {
                            activated(action.id(), &events);
                        }
                    }
                    *active.lock().await = false;
                })
                .detach();
                started.await.map_err(|_| DesktopError::Unavailable)??;
                *listening = true;
            }
        }
        proxy
            .add_notification(&format!("{}{id}", prefix()), notification)
            .await
            .map_err(portal_error)
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) async fn send(
        self,
        id: u64,
        title: String,
        body: String,
        events: Option<Sender<NativeUiEvent>>,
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
            if let Some(events) = events {
                if !self.listening.replace(true) {
                    app.on_system_notification_response(move |response, _| {
                        if response.action_id.is_none() {
                            activated(&response.tag, &events);
                        }
                    });
                }
            }
            app.show_system_notification(sumi::SystemNotification {
                tag: format!("{}{id}", prefix()).into(),
                title: title.into(),
                body: body.into(),
                actions: Vec::new(),
            });
            Ok(())
        })
    }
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
    fn activations_belong_to_this_host() {
        let (tx, rx) = std::sync::mpsc::channel();
        for tag in [
            "mirin-old-7".into(),
            format!("{}0", prefix()),
            format!("{}{}", prefix(), MAX_ID + 1),
            format!("{}7", prefix()),
        ] {
            activated(&tag, &tx);
        }
        assert_eq!(
            rx.try_recv().unwrap().kind,
            EventKind::Notification { id: 7 }
        );
        assert!(rx.try_recv().is_err());
    }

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
