//! `NSMenu` at a point of the window. AppKit tracks it in a run loop of its
//! own until it closes, so it opens from the run loop itself: opened inside a
//! task of the foreground executor (the main dispatch queue), nothing else on
//! that queue would run while it shows, and the window would freeze.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;

use block2::RcBlock;
use futures::channel::oneshot;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOn, NSEvent, NSEventModifierFlags, NSEventType, NSMenu,
    NSMenuItem, NSWindow,
};
use objc2_core_foundation::{kCFRunLoopDefaultMode, CFRunLoop};
use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSString};
use sumi::{AsyncApp, WindowHandle};

use super::super::{DesktopError, Payload};
use super::{chord, At, Row};
use crate::window::RootView;

define_class!(
    // SAFETY: NSObject has no extra subclass requirements. The target and
    // its selector are only used by AppKit on the main thread.
    #[unsafe(super = NSObject)]
    #[name = "MirinMetalPopupMenuTarget"]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<String>>]
    struct Target;

    impl Target {
        // SAFETY: This is the void, single-sender signature of an AppKit action.
        #[unsafe(method(mirinChoose:))]
        fn choose(&self, sender: &NSMenuItem) {
            let id = sender.representedObject();
            *self.ivars().borrow_mut() = id
                .and_then(|id| id.downcast::<NSString>().ok())
                .map(|id| id.to_string());
        }
    }
);

struct Open {
    name: u64,
    menu: Retained<NSMenu>,
    /// The items keep only a weak reference to it.
    target: Retained<Target>,
    is_closed: Cell<bool>,
}

/// The menu that shows, if one does.
#[derive(Clone, Default)]
pub(in crate::desktop) struct PopupMenus(Rc<RefCell<Option<Rc<Open>>>>);

impl PopupMenus {
    /// Shows a menu. An update or a close can name it from here on; what this
    /// returns waits for it to close, with the chosen row's id or none.
    pub(in crate::desktop) fn show(
        &self,
        name: u64,
        rows: &[Row],
        at: At,
        window: WindowHandle<RootView>,
        cx: &mut AsyncApp,
    ) -> Result<impl Future<Output = Payload> + use<>, DesktopError> {
        let main = MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
        let native = window
            .update(cx, |_, window, _| crate::desktop::appkit_window(window))
            .ok()
            .flatten()
            .ok_or(DesktopError::Unavailable)?;
        // SAFETY: NSObject's init initializes the allocated object.
        let target: Retained<Target> = unsafe {
            msg_send![
                super(Target::alloc(main).set_ivars(RefCell::default())),
                init
            ]
        };
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        fill(&menu, rows, &target, main);
        let open = Rc::new(Open {
            name,
            menu,
            target,
            is_closed: Cell::new(false),
        });
        let (done, closed) = oneshot::channel();
        let (shown, done) = (open.clone(), Cell::new(Some(done)));
        when_idle(RcBlock::new(move || {
            let Some(done) = done.take() else { return };
            if !shown.is_closed.get() {
                shown.track(&native, at, main);
            }
            let _ = done.send(());
        }))?;
        if let Some(previous) = self.0.replace(Some(open.clone())) {
            previous.close();
        }
        let shown = self.0.clone();
        Ok(async move {
            let _ = closed.await;
            let mut current = shown.borrow_mut();
            if current.as_ref().is_some_and(|now| Rc::ptr_eq(now, &open)) {
                *current = None;
            }
            Payload::Text(open.target.ivars().take())
        })
    }

    /// Replaces the rows of menu `name` while it shows.
    pub(in crate::desktop) fn update(
        &self,
        name: u64,
        rows: &[Row],
    ) -> Result<Payload, DesktopError> {
        let main = MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
        if let Some(open) = self.named(name) {
            open.menu.removeAllItems();
            fill(&open.menu, rows, &open.target, main);
        }
        Ok(Payload::Done)
    }

    /// Closes menu `name`, as Escape does.
    pub(in crate::desktop) fn close(&self, name: u64) -> Result<Payload, DesktopError> {
        if let Some(open) = self.named(name) {
            open.close();
        }
        Ok(Payload::Done)
    }

    fn named(&self, name: u64) -> Option<Rc<Open>> {
        self.0.borrow().clone().filter(|open| open.name == name)
    }
}

impl Open {
    fn close(&self) {
        self.is_closed.set(true);
        self.menu.cancelTracking();
    }

    /// Returns once the menu has closed and its row's action has run.
    fn track(&self, window: &NSWindow, at: At, main: MainThreadMarker) {
        let Some(view) = window.contentView() else {
            return;
        };
        let held = NSEvent::pressedMouseButtons();
        let height = view.frame().size.height;
        let y = if view.isFlipped() {
            at.y
        } else {
            height - at.y
        };
        self.menu.popUpMenuPositioningItem_atLocation_inView(
            None,
            NSPoint::new(at.x, y),
            Some(&view),
        );
        // The menu took the release of the button that opened it, and the
        // window would think that button still down.
        for (bit, kind) in [
            (1, NSEventType::LeftMouseUp),
            (2, NSEventType::RightMouseUp),
        ] {
            if held & bit != 0 && NSEvent::pressedMouseButtons() & bit == 0 {
                release(window, kind, main);
            }
        }
    }
}

fn release(window: &NSWindow, kind: NSEventType, main: MainThreadMarker) {
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        window.mouseLocationOutsideOfEventStream(),
        NSEventModifierFlags::empty(),
        0.0,
        window.windowNumber(),
        None,
        0,
        1,
        0.0,
    );
    if let Some(event) = event {
        NSApplication::sharedApplication(main).postEvent_atStart(&event, false);
    }
}

/// Runs `block` from the main run loop, outside any task, and not while
/// another menu or a drag tracks (the default mode only).
fn when_idle(block: RcBlock<dyn Fn()>) -> Result<(), DesktopError> {
    let main = CFRunLoop::main().ok_or(DesktopError::Unavailable)?;
    // SAFETY: The mode is a constant string, and the block only runs on the
    // main thread, which made it.
    unsafe {
        let mode = kCFRunLoopDefaultMode.ok_or(DesktopError::Unavailable)?;
        main.perform_block(Some(mode), Some(&block));
    }
    main.wake_up();
    Ok(())
}

fn fill(menu: &NSMenu, rows: &[Row], target: &Target, main: MainThreadMarker) {
    for row in rows {
        menu.addItem(&item(row, target, main));
    }
}

fn item(row: &Row, target: &Target, main: MainThreadMarker) -> Retained<NSMenuItem> {
    match row {
        Row::Separator {} => NSMenuItem::separatorItem(main),
        Row::Header { label } => {
            NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(label), main)
        }
        Row::Submenu {
            label,
            disabled,
            items,
        } => {
            let item = NSMenuItem::new(main);
            item.setTitle(&NSString::from_str(label));
            item.setEnabled(!disabled);
            let menu = NSMenu::new(main);
            menu.setAutoenablesItems(false);
            fill(&menu, items, target, main);
            item.setSubmenu(Some(&menu));
            item
        }
        Row::Command {
            id,
            label,
            shortcut,
            checked,
            disabled,
        } => {
            let item = NSMenuItem::new(main);
            item.setTitle(&NSString::from_str(label));
            item.setEnabled(!disabled);
            if *checked {
                item.setState(NSControlStateValueOn);
            }
            if let Some(chord) = chord(shortcut) {
                item.setKeyEquivalent(&NSString::from_str(&chord.key.to_ascii_lowercase()));
                let held = [
                    (chord.command, NSEventModifierFlags::Command),
                    (chord.control, NSEventModifierFlags::Control),
                    (chord.option, NSEventModifierFlags::Option),
                    (chord.shift, NSEventModifierFlags::Shift),
                ];
                item.setKeyEquivalentModifierMask(
                    held.into_iter()
                        .filter(|(is_held, _)| *is_held)
                        .fold(NSEventModifierFlags::empty(), |mask, (_, flag)| mask | flag),
                );
            }
            // SAFETY: The selector is the target's, which outlives the menu,
            // and the object is the string that selector reads back.
            unsafe {
                let id = NSString::from_str(id);
                let id: &AnyObject = &id;
                item.setRepresentedObject(Some(id));
                item.setTarget(Some(target));
                item.setAction(Some(sel!(mirinChoose:)));
            }
            item
        }
    }
}
