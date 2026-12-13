//! XDG Inhibit returns a live request handle directly. Its lifetime is the
//! inhibition. Close it on disable and isolate it on its own bus connection
//! so the portal removes the inhibition if the driver or host disappears.

use std::{collections::HashMap, future::Future, time::Duration};

use futures::channel::oneshot;
use zbus::{
    connection::Builder,
    zvariant::{OwnedObjectPath, Value},
    Connection,
};

use super::DesktopError;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
// org.freedesktop.portal.Inhibit.Inhibit flags. Request only idle inhibition.
// https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Inhibit.html
const IDLE: u32 = 8;

struct Guard {
    bus: Connection,
    handle: OwnedObjectPath,
}

impl Guard {
    async fn acquire() -> Result<Self, DesktopError> {
        let bus = Builder::session()
            .map_err(|_| DesktopError::Unavailable)?
            .method_timeout(Duration::from_secs(5))
            .build()
            .await
            .map_err(|_| DesktopError::Unavailable)?;
        let options = HashMap::from([
            ("handle_token", Value::from("mirin_idle")),
            (
                "reason",
                Value::from("An operation in a Mirin Metal app is running."),
            ),
        ]);
        let response = bus
            .call_method(
                Some(PORTAL),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Inhibit"),
                "Inhibit",
                &("", IDLE, options),
            )
            .await
            .map_err(portal_error)?;
        let handle: OwnedObjectPath = response
            .body()
            .deserialize()
            .map_err(|_| DesktopError::Failed)?;
        if !handle
            .as_str()
            .starts_with("/org/freedesktop/portal/desktop/request/")
        {
            return Err(DesktopError::Failed);
        }
        Ok(Self { bus, handle })
    }

    async fn release(self) -> Result<(), DesktopError> {
        self.bus
            .call_method(
                Some(PORTAL),
                self.handle.as_str(),
                Some("org.freedesktop.portal.Request"),
                "Close",
                &(),
            )
            .await
            .map(|_| ())
            .map_err(portal_error)
    }
}

fn portal_error(error: zbus::Error) -> DesktopError {
    match error {
        zbus::Error::MethodError(name, _, _)
            if matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.UnknownInterface"
                    | "org.freedesktop.DBus.Error.UnknownMethod"
            ) =>
        {
            DesktopError::Unsupported
        }
        _ => DesktopError::Unavailable,
    }
}

#[derive(Default)]
pub(super) struct Idle {
    // Chain just these commands. A disable that arrives while the portal
    // is granting an earlier enable must still release that guard.
    previous: Option<oneshot::Receiver<Guard>>,
}

impl Idle {
    pub(super) fn set(
        &mut self,
        enabled: bool,
    ) -> impl Future<Output = Result<(), DesktopError>> + 'static {
        let (send, receive) = oneshot::channel();
        let previous = self.previous.replace(receive);
        async move {
            let active = match previous {
                Some(receive) => receive.await.ok(),
                None => None,
            };
            if enabled {
                let guard = match active {
                    Some(guard) => guard,
                    None => Guard::acquire().await?,
                };
                if let Err(unclaimed) = send.send(guard) {
                    unclaimed.release().await?;
                }
            } else if let Some(guard) = active {
                guard.release().await?;
            }
            Ok(())
        }
    }
}
