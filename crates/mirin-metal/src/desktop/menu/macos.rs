//! The host owns AppKit's menu and the targets of its enabled commands.
//! No keyboard bindings or callbacks accumulate when replacing a menu.
use super::{chord, Group, Item};
use crate::desktop::DesktopError;
use crate::{EventKind, NativeUiEvent};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOn, NSEventModifierFlags, NSMenu, NSMenuItem,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSString};
use std::sync::mpsc::Sender;

struct Command {
    revision: u64,
    id: String,
    events: Sender<NativeUiEvent>,
}

define_class!(
    // SAFETY: NSObject has no extra subclass requirements. The target and
    // its selector are only used by AppKit on the main thread.
    #[unsafe(super = NSObject)]
    #[name = "MirinMetalMenuTarget"]
    #[thread_kind = MainThreadOnly]
    #[ivars = Command]
    struct Target;

    impl Target {
        // SAFETY: This is the void, single-sender signature of an AppKit action.
        #[unsafe(method(mirinSelectCommand:))]
        fn select(&self, _sender: &NSObject) {
            let command = self.ivars();
            let _ = command.events.send(NativeUiEvent {
                kind: EventKind::ApplicationMenu {
                    revision: command.revision,
                    id: command.id.clone(),
                },
                node_id: "root".into(),
                bounds: None,
            });
        }
    }
);

#[derive(Default)]
pub(in crate::desktop) struct ApplicationMenu {
    original: Option<Retained<NSMenu>>,
    installed: Option<Retained<NSMenu>>,
    // NSMenuItem keeps only a weak reference to its target.
    targets: Vec<Retained<Target>>,
}

impl ApplicationMenu {
    pub(in crate::desktop) fn set(
        &mut self,
        revision: u64,
        groups: Vec<Group>,
        events: Sender<NativeUiEvent>,
    ) -> Result<(), DesktopError> {
        let mtm = MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
        let app = NSApplication::sharedApplication(mtm);
        if groups.is_empty() {
            if self.installed.is_some() {
                app.setMainMenu(self.original.as_deref());
                *self = Self::default();
            }
            return Ok(());
        }
        let bar = NSMenu::new(mtm);
        let mut targets = vec![];
        for group in groups {
            let name = NSString::from_str(&group.label);
            let top = NSMenuItem::new(mtm);
            top.setTitle(&name);
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &name);
            menu.setAutoenablesItems(false);
            for entry in group.items {
                let Item::Command {
                    id,
                    label,
                    shortcut,
                    checked,
                    disabled,
                } = entry
                else {
                    menu.addItem(&NSMenuItem::separatorItem(mtm));
                    continue;
                };
                let (key, shift) = chord(&shortcut).unwrap_or(("", false));
                // SAFETY: Only attach our selector to items whose target
                // implements it. Disabled entries have no action at all.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(&label),
                        (!disabled).then_some(sel!(mirinSelectCommand:)),
                        &NSString::from_str(&key.to_ascii_lowercase()),
                    )
                };
                if shift {
                    item.setKeyEquivalentModifierMask(
                        NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
                    );
                }
                item.setEnabled(!disabled);
                if checked {
                    item.setState(NSControlStateValueOn);
                }
                if !disabled {
                    let target = Target::alloc(mtm).set_ivars(Command {
                        id,
                        revision,
                        events: events.clone(),
                    });
                    // SAFETY: NSObject's init initializes the allocated object.
                    // We retain it until this menu has been removed from the app.
                    unsafe {
                        let target: Retained<Target> = msg_send![super(target), init];
                        item.setTarget(Some(&target));
                        targets.push(target);
                    }
                }
                menu.addItem(&item);
            }
            top.setSubmenu(Some(&menu));
            bar.addItem(&top);
        }
        if self.installed.is_none() {
            self.original = app.mainMenu();
        }
        app.setMainMenu(Some(&bar));
        self.installed = Some(bar);
        self.targets = targets;
        Ok(())
    }
}
