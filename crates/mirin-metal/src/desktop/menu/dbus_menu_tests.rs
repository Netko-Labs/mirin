use super::*;
use crate::EventKind;
use zbus::zvariant::Type;

#[test]
fn static_tree_matches_dbusmenu_wire_and_only_clicks_dispatch() {
    let (events, rx) = std::sync::mpsc::channel();
    let menu = Menu::tray(events);
    let (revision, root) = menu.get_layout(0, -1, vec![]).unwrap();
    assert_eq!(revision, 1);
    assert_eq!(Layout::SIGNATURE.to_string(), "(ia{sv}av)");
    assert_eq!(root.2.len(), 2);
    assert_eq!(root.2[0].value_signature(), Layout::SIGNATURE);
    let (_, shallow) = menu.get_layout(0, 0, vec![]).unwrap();
    assert!(shallow.2.is_empty());
    let labels = menu
        .get_group_properties(vec![1, 2], vec!["label".into()])
        .unwrap();
    assert_eq!(labels[0].1.len(), 1);
    assert_eq!(<&str>::try_from(&labels[0].1["label"]).unwrap(), "Show");
    assert_eq!(<&str>::try_from(&labels[1].1["label"]).unwrap(), "Quit");
    menu.event(0, "opened".into(), 0i32.into(), 0).unwrap();
    assert!(menu.event(0, "clicked".into(), 0i32.into(), 0).is_err());
    let errors = menu
        .event_group(
            [1, 3, 2]
                .map(|id| (id, "clicked".into(), 0i32.into(), 0))
                .to_vec(),
        )
        .unwrap();
    assert_eq!(errors, [3]);
    assert_eq!(rx.try_recv().unwrap().kind, EventKind::Tray);
    assert_eq!(rx.try_recv().unwrap().kind, EventKind::TrayQuit);
    assert!(rx.try_recv().is_err());
}

pub(in crate::desktop::menu) struct TestBus(std::process::Child);

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl TestBus {
    pub(in crate::desktop::menu) fn start() -> std::io::Result<(Self, String)> {
        use std::{
            io::{BufRead, BufReader},
            process::{Command, Stdio},
        };
        // No watcher or panel on the developer's desktop sees this bus.
        let mut bus = Self(
            Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()?,
        );
        let mut address = String::new();
        BufReader::new(bus.0.stdout.take().unwrap()).read_line(&mut address)?;
        Ok((bus, address.trim().to_owned()))
    }
}

#[test]
fn private_bus_serves_layout_and_forwards_quit() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::Duration;
    use zbus::connection::Builder;

    let (_bus, address) = TestBus::start()?;
    let address = address.as_str();
    let (events, rx) = std::sync::mpsc::channel();
    futures::executor::block_on(async {
        let owner = Builder::address(address)?
            .serve_at(PATH, Menu::tray(events))?
            .build()
            .await?;
        let panel = Builder::address(address)?
            .method_timeout(Duration::from_secs(5))
            .build()
            .await?;
        let proxy = zbus::Proxy::new(
            &panel,
            owner.unique_name().unwrap(),
            PATH,
            "com.canonical.dbusmenu",
        )
        .await?;
        let reply = proxy
            .call_method("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
            .await?;
        let (revision, (root, _, children)) = reply
            .body()
            .deserialize::<(u32, (i32, Properties, Vec<OwnedValue>))>()?;
        assert_eq!((revision, root, children.len()), (1, 0, 2));
        proxy
            .call_method("Event", &(2i32, "clicked", Value::from(0i32), 0u32))
            .await?;
        assert_eq!(rx.try_recv().unwrap().kind, EventKind::TrayQuit);
        Ok(())
    })
}

#[test]
fn application_groups_expose_shortcuts_and_only_enabled_command_events() {
    let (events, rx) = std::sync::mpsc::channel();
    let item = |disabled| Item::Command {
        id: if disabled { "disabled" } else { "save" }.into(),
        label: "Save_As".into(),
        shortcut: "Cmd+Shift+S".into(),
        checked: true,
        disabled,
    };
    let group = Group {
        label: "File".into(),
        items: vec![item(false), Item::Separator {}, item(true)],
    };
    let menu = Menu::application(123, vec![group], events);
    assert_eq!(menu.node(0).unwrap().children, [1]);
    assert_eq!(menu.node(1).unwrap().children, [2, 3, 4]);
    let props = menu.properties(2, &[]).unwrap();
    assert_eq!(<&str>::try_from(&props["label"]).unwrap(), "Save__As");
    assert_eq!(props["shortcut"].value_signature().to_string(), "aas");
    assert_eq!(i32::try_from(&props["toggle-state"]).unwrap(), 1);
    assert_eq!(
        <&str>::try_from(&menu.properties(3, &[]).unwrap()["type"]).unwrap(),
        "separator"
    );
    assert!(!bool::try_from(&menu.properties(4, &[]).unwrap()["enabled"]).unwrap());
    for id in [-1, 0, 1, 3, 4, 5] {
        assert!(menu.activate(id, "clicked").is_err());
    }
    menu.activate(2, "clicked").unwrap();
    assert_eq!(
        rx.try_recv().unwrap().kind,
        EventKind::ApplicationMenu {
            revision: 123,
            id: "save".into()
        }
    );
    assert!(rx.try_recv().is_err());
}
