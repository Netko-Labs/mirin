//! A global X11 menu is an optional presentation of the window's commands.
//! Never start a desktop service or wait for it before enabling accelerators.
use std::{cell::Cell, rc::Rc, sync::mpsc::Sender, time::Duration};

use futures::{channel::mpsc, StreamExt};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{AsyncApp, Subscription, WindowHandle};
use zbus::{
    connection::Builder, fdo::DBusProxy, names::OwnedUniqueName, zvariant::ObjectPath, Connection,
};

use super::{
    dbus_menu::{Menu as Tree, PATH},
    Group,
};
use crate::{window::RootView, NativeUiEvent};

const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const REGISTRAR_PATH: &str = "/com/canonical/AppMenu/Registrar";

#[derive(Default)]
pub(super) struct Menu {
    updates: Option<Updates>,
    closed: Option<Subscription>,
}

impl Menu {
    pub(super) fn set(
        &mut self,
        revision: u64,
        groups: Vec<Group>,
        events: Sender<NativeUiEvent>,
        window: WindowHandle<RootView>,
        cx: &mut AsyncApp,
    ) {
        self.closed = None;
        let xid = window
            .update(cx, |_, window, _| {
                let handle = HasWindowHandle::window_handle(window).ok()?;
                let xid = match handle.as_raw() {
                    RawWindowHandle::Xcb(raw) => raw.window.get(),
                    RawWindowHandle::Xlib(raw) => u32::try_from(raw.window).ok()?,
                    _ => return None,
                };
                Some((xid, sumi::Window::window_handle(window).window_id()))
            })
            .ok()
            .flatten();
        let Some((xid, window_id)) = xid.filter(|_| !groups.is_empty()) else {
            if let Some(queue) = &mut self.updates {
                queue.send(Change::Remove);
            }
            return;
        };
        let queue = self.updates.get_or_insert_with(|| Updates::new(cx));
        queue.send(Change::Install(
            xid,
            Tree::application(revision, groups, events),
        ));
        let mut cleanup = queue.clone();
        self.closed = Some(cx.update(|app| {
            app.on_window_closed(move |_, closed| {
                if closed == window_id {
                    cleanup.send(Change::Remove);
                }
            })
        }));
    }
}

enum Change {
    Install(u32, Tree),
    Remove,
}

// A single consumer serializes unregister/register across replacements. At
// most one newer tree is queued while a session bus round trip is in flight.
#[derive(Clone)]
struct Updates {
    next: Rc<Cell<Option<Change>>>,
    wake: mpsc::Sender<()>,
}

impl Updates {
    fn new(cx: &AsyncApp) -> Self {
        let (wake, mut receiver) = mpsc::channel(0);
        let next = Rc::new(Cell::new(None));
        let pending = next.clone();
        cx.spawn(async move |_| {
            let mut active: Option<Registration> = None;
            while receiver.next().await.is_some() {
                let Some(mut change) = pending.take() else {
                    continue;
                };
                if let Some(registration) = active.take() {
                    registration.remove().await;
                    if let Some(latest) = pending.take() {
                        change = latest;
                    }
                }
                if let Change::Install(xid, menu) = change {
                    if let Ok(builder) = Builder::session() {
                        active = register(builder, xid, menu).await.ok();
                    }
                }
            }
            if let Some(registration) = active {
                registration.remove().await;
            }
        })
        .detach();
        Self { next, wake }
    }

    fn send(&mut self, change: Change) {
        self.next.set(Some(change));
        // A full queue already has a wake pending for the latest value.
        let _ = self.wake.try_send(());
    }
}

struct Registration {
    bus: Connection,
    owner: OwnedUniqueName,
    xid: u32,
}

async fn register(builder: Builder<'_>, xid: u32, menu: Tree) -> zbus::Result<Registration> {
    let bus = builder
        .method_timeout(Duration::from_secs(3))
        .serve_at(PATH, menu)?
        .build()
        .await?;
    // Resolve the advertised owner first. Addressing its unique name avoids
    // activation and keeps an old window from unregistering with a new service.
    let owner = DBusProxy::new(&bus)
        .await?
        .get_name_owner(REGISTRAR.try_into()?)
        .await?;
    bus.call_method(
        Some(&owner),
        REGISTRAR_PATH,
        Some(REGISTRAR),
        "RegisterWindow",
        &(xid, ObjectPath::from_static_str_unchecked(PATH)),
    )
    .await?;
    Ok(Registration { bus, owner, xid })
}

impl Registration {
    async fn remove(self) {
        let _ = self
            .bus
            .call_method(
                Some(&self.owner),
                REGISTRAR_PATH,
                Some(REGISTRAR),
                "UnregisterWindow",
                &(self.xid,),
            )
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::super::dbus_menu::tests::TestBus;
    use super::*;

    struct Registrar(Sender<(u32, String)>);

    #[zbus::interface(name = "com.canonical.AppMenu.Registrar")]
    impl Registrar {
        fn register_window(&self, window_id: u32, menu_object_path: ObjectPath<'_>) {
            let _ = self.0.send((window_id, menu_object_path.to_string()));
        }

        fn unregister_window(&self, window_id: u32) {
            let _ = self.0.send((window_id, String::new()));
        }
    }

    #[test]
    fn registers_only_with_an_existing_registrar_and_removes_the_same_window(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (_bus, address) = TestBus::start()?;
        let address = address.as_str();
        let (events, _) = std::sync::mpsc::channel();
        let tree = || Tree::application(1, vec![], events.clone());
        futures::executor::block_on(async {
            assert!(register(Builder::address(address)?, 77, tree())
                .await
                .is_err());
            let (tx, rx) = std::sync::mpsc::channel();
            let _owner = Builder::address(address)?
                .name(REGISTRAR)?
                .serve_at(REGISTRAR_PATH, Registrar(tx))?
                .build()
                .await?;
            let registration = register(Builder::address(address)?, 77, tree()).await?;
            assert_eq!(rx.try_recv().unwrap(), (77, PATH.to_owned()));
            registration.remove().await;
            assert_eq!(rx.try_recv().unwrap(), (77, String::new()));
            assert!(rx.try_recv().is_err());
            Ok(())
        })
    }
}
