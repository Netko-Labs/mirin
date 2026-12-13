//! One immutable DBusMenu tree per desktop registration. Numeric node IDs
//! index the validated tree. Only enabled leaf IDs carry a driver event.
use std::{collections::HashMap, sync::mpsc::Sender};

use zbus::{
    fdo,
    zvariant::{OwnedValue, Str, Value},
};

use super::{chord, Group, Item};
use crate::{EventKind, NativeUiEvent};

pub(in crate::desktop) const PATH: &str = "/Menu";
type Properties = HashMap<String, OwnedValue>;
type Layout = (i32, Properties, Vec<Value<'static>>);
type MenuEvent = (i32, String, OwnedValue, u32);

#[derive(Default)]
struct Node {
    properties: Properties,
    children: Vec<i32>,
    event: Option<EventKind>,
}

impl Node {
    fn text(&mut self, name: &str, value: &str) {
        self.properties.insert(name.into(), Str::from(value).into());
    }
}

pub(in crate::desktop) struct Menu {
    nodes: Vec<Node>,
    events: Sender<NativeUiEvent>,
}

fn unknown() -> fdo::Error {
    fdo::Error::InvalidArgs("Unknown menu item".into())
}

impl Menu {
    fn new(events: Sender<NativeUiEvent>) -> Self {
        let mut root = Node::default();
        root.text("children-display", "submenu");
        Self {
            nodes: vec![root],
            events,
        }
    }

    fn add(
        &mut self,
        parent: usize,
        label: &str,
        enabled: bool,
        event: Option<EventKind>,
    ) -> usize {
        let id = self.nodes.len();
        let mut node = Node::default();
        if !label.is_empty() {
            // DBusMenu treats single underscores as mnemonic markers.
            node.text("label", &label.replace('_', "__"));
        }
        node.properties.insert("enabled".into(), enabled.into());
        node.properties.insert("visible".into(), true.into());
        if enabled {
            node.event = event;
        }
        self.nodes[parent].children.push(id as i32);
        self.nodes.push(node);
        id
    }

    pub(in crate::desktop) fn tray(events: Sender<NativeUiEvent>) -> Self {
        let mut menu = Self::new(events);
        menu.add(0, "Show", true, Some(EventKind::Tray));
        menu.add(0, "Quit", true, Some(EventKind::TrayQuit));
        menu
    }

    pub(super) fn application(
        revision: u64,
        groups: Vec<Group>,
        events: Sender<NativeUiEvent>,
    ) -> Self {
        let mut menu = Self::new(events);
        for group in groups {
            let parent = menu.add(0, &group.label, true, None);
            menu.nodes[parent].text("children-display", "submenu");
            for item in group.items {
                let Item::Command {
                    id,
                    label,
                    shortcut,
                    checked,
                    disabled,
                } = item
                else {
                    let child = menu.add(parent, "", false, None);
                    menu.nodes[child].text("type", "separator");
                    continue;
                };
                let event = EventKind::ApplicationMenu { revision, id };
                let child = menu.add(parent, &label, !disabled, Some(event));
                let node = &mut menu.nodes[child];
                if checked {
                    node.text("toggle-type", "checkmark");
                    node.properties.insert("toggle-state".into(), 1i32.into());
                }
                if let Some((key, shift)) = chord(&shortcut) {
                    let keys = if shift {
                        vec!["Control", "Shift", key]
                    } else {
                        vec!["Control", key]
                    };
                    if let Ok(shortcut) = OwnedValue::try_from(Value::from(vec![keys])) {
                        node.properties.insert("shortcut".into(), shortcut);
                    }
                }
            }
        }
        menu
    }

    fn node(&self, id: i32) -> fdo::Result<&Node> {
        self.nodes.get(id as usize).ok_or_else(unknown)
    }

    fn properties(&self, id: i32, names: &[String]) -> fdo::Result<Properties> {
        let mut properties = self.node(id)?.properties.clone();
        if !names.is_empty() {
            properties.retain(|key, _| names.contains(key));
        }
        Ok(properties)
    }

    fn layout(&self, id: i32, depth: i32, names: &[String]) -> fdo::Result<Layout> {
        let mut children = Vec::new();
        if depth != 0 {
            for &child in &self.node(id)?.children {
                children.push(Value::from(self.layout(
                    child,
                    depth.saturating_sub(1),
                    names,
                )?));
            }
        }
        Ok((id, self.properties(id, names)?, children))
    }

    fn activate(&self, id: i32, event: &str) -> fdo::Result<()> {
        let node = self.node(id)?;
        if event == "clicked" {
            let kind = node.event.clone().ok_or_else(unknown)?;
            let _ = self.events.send(NativeUiEvent {
                node_id: "root".into(),
                kind,
                bounds: None,
            });
        }
        Ok(())
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        4
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout)> {
        // Every replacement gets a new connection and revision namespace.
        Ok((1, self.layout(parent_id, recursion_depth, &property_names)?))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> fdo::Result<Vec<(i32, Properties)>> {
        (0..self.nodes.len() as i32)
            .filter(|id| ids.is_empty() || ids.contains(id))
            .map(|id| Ok((id, self.properties(id, &property_names)?)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> fdo::Result<OwnedValue> {
        self.node(id)?
            .properties
            .get(&name)
            .cloned()
            .ok_or(fdo::Error::UnknownProperty(name))
    }

    fn event(
        &self,
        id: i32,
        event_id: String,
        _data: OwnedValue,
        _timestamp: u32,
    ) -> fdo::Result<()> {
        self.activate(id, &event_id)
    }

    fn event_group(&self, events: Vec<MenuEvent>) -> fdo::Result<Vec<i32>> {
        if events.len() > 64 {
            return Err(fdo::Error::InvalidArgs("Too many menu events".into()));
        }
        Ok(events
            .into_iter()
            .filter_map(|(id, event, _, _)| self.activate(id, &event).is_err().then_some(id))
            .collect())
    }

    fn about_to_show(&self, id: i32) -> fdo::Result<bool> {
        self.node(id).map(|_| false)
    }

    #[zbus(out_args("updatesNeeded", "idErrors"))]
    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (
            Vec::new(),
            ids.into_iter()
                .filter(|id| self.node(*id).is_err())
                .collect(),
        )
    }
}

#[cfg(test)]
#[path = "dbus_menu_tests.rs"]
pub(super) mod tests;
