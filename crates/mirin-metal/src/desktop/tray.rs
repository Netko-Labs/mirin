//! A host owns at most one tray item. It can remain active while the window is hidden.

#[cfg(not(target_os = "windows"))]
use std::future::Future;
use std::sync::mpsc::Sender;

#[cfg(not(target_os = "windows"))]
use super::DesktopError;
use crate::{EventKind, NativeUiEvent};

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrayOptions {
    pub(super) title: String,
    pub(super) icon: String,
    pub(super) tooltip: String,
    #[serde(default)]
    pub(super) menu: bool,
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(super) fn emit(events: &Sender<NativeUiEvent>, kind: EventKind) {
    // A native menu can still be closing as the driver goes away.
    let _ = std::panic::catch_unwind(|| {
        let _ = events.send(NativeUiEvent {
            node_id: "root".into(),
            kind,
            bounds: None,
        });
    });
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn command(id: i32) -> Option<EventKind> {
    match id {
        1 => Some(EventKind::Tray),
        2 => Some(EventKind::TrayQuit),
        _ => None,
    }
}

impl TrayOptions {
    pub(super) fn valid(&self) -> bool {
        !self.title.trim().is_empty()
            && !self.title.contains(char::is_control)
            && !self.tooltip.contains('\0')
            && self.icon.len() <= 128
            && self
                .icon
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && self
                .icon
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
pub(super) mod windows_menu;
#[cfg(target_os = "windows")]
pub(super) use super::win32::Tray;
#[cfg(target_os = "macos")]
pub(super) use macos::Tray;

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
#[derive(Default)]
pub(super) struct Tray {
    _private: (),
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl Tray {
    pub(super) fn set(
        &mut self,
        _options: Option<TrayOptions>,
        _events: Sender<NativeUiEvent>,
    ) -> impl Future<Output = Result<(), DesktopError>> + 'static {
        std::future::ready(Err(DesktopError::Unsupported))
    }
}

#[cfg(target_os = "linux")]
pub(super) use platform::Tray;

#[cfg(target_os = "linux")]
mod platform {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use zbus::connection::{Builder, Connection};

    use super::*;
    use crate::desktop::menu::dbus_menu;

    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    const ITEM_PATH: &str = "/StatusNotifierItem";

    #[derive(Default)]
    pub(in crate::desktop) struct Tray {
        current: Rc<RefCell<Registration>>,
    }

    #[derive(Default)]
    struct Registration {
        revision: u64,
        // The item disappears from the watcher when its dedicated bus disconnects.
        connection: Option<Connection>,
    }

    impl Tray {
        pub(in crate::desktop) fn set(
            &mut self,
            options: Option<TrayOptions>,
            events: Sender<NativeUiEvent>,
        ) -> impl Future<Output = Result<(), DesktopError>> + 'static {
            let current = self.current.clone();
            let revision = {
                let mut state = current.borrow_mut();
                state.revision += 1;
                state.revision
            };
            async move {
                let connection = if let Some(options) = options {
                    let name = format!(
                        "org.kde.StatusNotifierItem-{}-{revision}",
                        std::process::id()
                    );
                    let item = Item { options, events };
                    Some(
                        register(&name, item)
                            .await
                            .map_err(|_| DesktopError::Unavailable)?,
                    )
                } else {
                    None
                };
                let mut state = current.borrow_mut();
                if state.revision != revision {
                    return Err(DesktopError::Unavailable);
                }
                state.connection = connection;
                Ok(())
            }
        }
    }

    async fn register(name: &str, item: Item) -> zbus::Result<Connection> {
        let mut builder = Builder::session()?
            .method_timeout(Duration::from_secs(5))
            .name(name)?;
        if item.options.menu {
            builder =
                builder.serve_at(dbus_menu::PATH, dbus_menu::Menu::tray(item.events.clone()))?;
        }
        let bus = builder.serve_at(ITEM_PATH, item)?.build().await?;
        bus.call_method(
            Some(WATCHER),
            "/StatusNotifierWatcher",
            Some(WATCHER),
            "RegisterStatusNotifierItem",
            &(name,),
        )
        .await?;
        Ok(bus)
    }

    struct Item {
        options: TrayOptions,
        events: Sender<NativeUiEvent>,
    }
    type ToolTip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);

    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl Item {
        #[zbus(property)]
        fn category(&self) -> &str {
            "ApplicationStatus"
        }

        #[zbus(property)]
        fn id(&self) -> String {
            format!("mirin-{}", std::process::id())
        }

        #[zbus(property)]
        fn title(&self) -> &str {
            &self.options.title
        }

        #[zbus(property)]
        fn status(&self) -> &str {
            "Active"
        }

        #[zbus(property)]
        fn icon_name(&self) -> &str {
            &self.options.icon
        }

        #[zbus(property)]
        fn tool_tip(&self) -> ToolTip {
            (
                self.options.icon.clone(),
                Vec::new(),
                self.options.title.clone(),
                self.options.tooltip.clone(),
            )
        }

        #[zbus(property)]
        fn item_is_menu(&self) -> bool {
            self.options.menu
        }

        #[zbus(property)]
        fn menu(&self) -> zbus::zvariant::ObjectPath<'static> {
            zbus::zvariant::ObjectPath::from_static_str_unchecked(if self.options.menu {
                dbus_menu::PATH
            } else {
                "/NO_DBUSMENU"
            })
        }

        fn activate(&self, _x: i32, _y: i32) {
            emit(&self.events, EventKind::Tray);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_named_icons_and_valid_strings_reach_the_desktop() {
        let mut item = TrayOptions {
            title: "Editor".into(),
            icon: "accessories-text-editor".into(),
            tooltip: "Open document".into(),
            menu: false,
        };
        assert!(item.valid());
        for icon in [
            "",
            ".hidden",
            "a/b",
            "/tmp/icon.svg",
            "title\0",
            &"x".repeat(129),
        ] {
            item.icon = icon.to_owned();
            assert!(!item.valid());
        }
        item.icon = "org.demo.Editor".into();
        item.tooltip.push('\0');
        assert!(!item.valid());
    }

    #[test]
    fn menu_is_opt_in_and_cancel_is_silent() {
        let original = r#"{"title":"Editor","icon":"edit","tooltip":"Open"}"#;
        assert!(!serde_json::from_str::<TrayOptions>(original).unwrap().menu);
        for (flag, expected) in [
            ("true", Some(true)),
            ("false", Some(false)),
            ("null", None),
            ("1", None),
        ] {
            let json = format!(r#"{{"menu":{flag},{}"#, &original[1..]);
            assert_eq!(
                serde_json::from_str::<TrayOptions>(&json)
                    .ok()
                    .map(|o| o.menu),
                expected
            );
        }
        assert_eq!(command(0), None);
        assert_eq!(command(1), Some(EventKind::Tray));
        assert_eq!(command(2), Some(EventKind::TrayQuit));
        assert_eq!(command(3), None);
    }
}
