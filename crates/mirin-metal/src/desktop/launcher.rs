//! Linux launcher progress. Hold one D-Bus connection so the desktop can
//! associate updates with the same sender and remove the indicator on exit.

use std::{collections::HashMap, future::Future, time::Duration};

use futures::channel::oneshot;
use zbus::{connection::Builder, fdo::DBusProxy, zvariant::Value, Connection};

use super::DesktopError;

#[derive(Default)]
pub(super) struct Launcher {
    // Each update passes the connection to the following one. A late
    // progress update must never re-show an indicator after it was cleared.
    previous: Option<oneshot::Receiver<Connection>>,
}

pub(super) enum Indicator {
    Progress(Option<f64>),
    Badge(Option<u32>),
}

impl Launcher {
    pub(super) fn set(
        &mut self,
        indicator: Indicator,
    ) -> impl Future<Output = Result<(), DesktopError>> + 'static {
        let (send, receive) = oneshot::channel();
        let previous = self.previous.replace(receive);
        async move {
            let bus = match previous {
                None => None,
                Some(previous) => previous.await.ok(),
            };
            let id = std::env::var("MIRIN_METAL_APP_ID").map_err(|_| DesktopError::Unavailable)?;
            let uri = launcher_uri(&id).ok_or(DesktopError::Invalid)?;
            let bus = match bus {
                Some(bus) => bus,
                None => Builder::session()
                    .map_err(|_| DesktopError::Unavailable)?
                    .method_timeout(Duration::from_secs(5))
                    .build()
                    .await
                    .map_err(|_| DesktopError::Unavailable)?,
            };
            if !available(&bus)
                .await
                .map_err(|_| DesktopError::Unavailable)?
            {
                return Err(DesktopError::Unsupported);
            }
            let state = match indicator {
                Indicator::Progress(value) => HashMap::from([
                    ("progress-visible", Value::from(value.is_some())),
                    ("progress", Value::from(value.unwrap_or_default())),
                ]),
                Indicator::Badge(count) => HashMap::from([
                    ("count-visible", Value::from(count.is_some())),
                    ("count", Value::from(i64::from(count.unwrap_or_default()))),
                ]),
            };
            bus.emit_signal(
                None::<&str>,
                "/com/canonical/unity/launcherentry/mirin",
                "com.canonical.Unity.LauncherEntry",
                "Update",
                &(uri, state),
            )
            .await
            .map_err(|_| DesktopError::Failed)?;
            let _ = send.send(bus);
            Ok(())
        }
    }
}

fn launcher_uri(id: &str) -> Option<String> {
    let name = id.strip_suffix(".desktop").unwrap_or(id);
    if name.len() > 247
        || name.split('.').any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    {
        return None;
    }
    Some(format!("application://{name}.desktop"))
}

async fn available(bus: &Connection) -> zbus::Result<bool> {
    let dbus = DBusProxy::new(bus).await?;
    // An Update is a signal and cannot report an absent receiver. Require
    // a desktop advertising the Unity launcher service before publishing.
    Ok(dbus
        .name_has_owner("com.canonical.Unity".try_into()?)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launcher_uses_a_desktop_file_id_and_never_a_path() {
        for id in ["com.example.Editor", "com.example.Editor.desktop"] {
            assert_eq!(
                launcher_uri(id).as_deref(),
                Some("application://com.example.Editor.desktop")
            );
        }
        for id in [
            "",
            ".desktop",
            "../app",
            "bad name",
            "file:///tmp/name",
            "app#other",
            "app?arg",
        ] {
            assert!(launcher_uri(id).is_none(), "{id}");
        }
    }
}
