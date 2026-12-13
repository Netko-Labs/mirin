//! One native status button per host. Updating it in place keeps its position
//! in the menu bar, including any position the user has chosen.

use objc2::{
    available, define_class, msg_send, rc::Retained, runtime::AnyObject, sel, DefinedClass,
    MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSCellImagePosition, NSImage, NSMenu, NSStatusBar, NSStatusBarButton, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, NSString};

use super::{emit, DesktopError, Future, NativeUiEvent, Sender, TrayOptions};
use crate::EventKind;

define_class!(
    // SAFETY: NSObject has no subclass invariants. The target is created and
    // invoked exclusively by the main thread and does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sender<NativeUiEvent>]
    struct MirinStatusTarget;

    impl MirinStatusTarget {
        // SAFETY: This is the single sender parameter of an NSControl action.
        #[unsafe(method(mirinActivateStatusItem:))]
        fn activate(&self, _sender: Option<&AnyObject>) {
            emit(self.ivars(), EventKind::Tray);
        }

        // SAFETY: AppKit passes the sender of this menu item action.
        #[unsafe(method(mirinQuitStatusItem:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            emit(self.ivars(), EventKind::TrayQuit);
        }
    }
);

#[derive(Default)]
pub(in crate::desktop) struct Tray {
    item: Option<Item>,
}

struct Item {
    status: Retained<NSStatusItem>,
    button: Retained<NSStatusBarButton>,
    // The button and menu items hold weak references to the same target.
    target: Retained<MirinStatusTarget>,
}

impl Tray {
    pub(in crate::desktop) fn set(
        &mut self,
        options: Option<TrayOptions>,
        events: Sender<NativeUiEvent>,
    ) -> impl Future<Output = Result<(), DesktopError>> + 'static {
        std::future::ready(self.apply(options, events))
    }

    fn apply(
        &mut self,
        options: Option<TrayOptions>,
        events: Sender<NativeUiEvent>,
    ) -> Result<(), DesktopError> {
        let main = MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
        let Some(options) = options else {
            self.item = None;
            return Ok(());
        };
        let item = match &self.item {
            Some(item) => item,
            None => self.item.insert(Item::new(main, events)?),
        };
        item.update(main, options);
        Ok(())
    }
}

impl Item {
    fn new(main: MainThreadMarker, events: Sender<NativeUiEvent>) -> Result<Self, DesktopError> {
        let bar = NSStatusBar::systemStatusBar();
        let status = bar.statusItemWithLength(NSVariableStatusItemLength);
        let Some(button) = status.button(main) else {
            bar.removeStatusItem(&status);
            return Err(DesktopError::Unavailable);
        };
        let allocated = MirinStatusTarget::alloc(main).set_ivars(events);
        // SAFETY: NSObject's designated initializer preserves the initialized ivars.
        let target: Retained<MirinStatusTarget> = unsafe { msg_send![super(allocated), init] };
        Ok(Self {
            status,
            button,
            target,
        })
    }

    fn update(&self, main: MainThreadMarker, options: TrayOptions) {
        if options.menu {
            let menu = NSMenu::new(main);
            for (title, action) in [
                ("Show", sel!(mirinActivateStatusItem:)),
                ("Quit", sel!(mirinQuitStatusItem:)),
            ] {
                // SAFETY: Both selectors take a single sender. The target
                // stays alive until the status item detaches its menu.
                unsafe {
                    let item = menu.addItemWithTitle_action_keyEquivalent(
                        &NSString::from_str(title),
                        Some(action),
                        &NSString::from_str(""),
                    );
                    item.setTarget(Some(&self.target));
                }
            }
            self.status.setMenu(Some(&menu));
        } else {
            self.status.setMenu(None);
            // SAFETY: Restore direct activation when the menu is disabled.
            // The target implements this exact one-argument action.
            unsafe {
                self.button.setTarget(Some(&self.target));
                self.button.setAction(Some(sel!(mirinActivateStatusItem:)));
            }
        }
        let title = NSString::from_str(&options.title);
        let image = if available!(macos = 11.0) {
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(&options.icon),
                Some(&title),
            )
        } else {
            None
        };
        // A cross-platform app may send a freedesktop theme name. Fall back
        // to the title so the control remains visible and actionable.
        self.button.setTitle(&title);
        self.button.setImage(image.as_deref());
        self.button.setImagePosition(if image.is_some() {
            NSCellImagePosition::ImageOnly
        } else {
            NSCellImagePosition::NoImage
        });
        self.button
            .setToolTip(Some(&NSString::from_str(&options.tooltip)));
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        self.status.setMenu(None);
        // SAFETY: Clear the action before its target while both are alive.
        unsafe {
            self.button.setAction(None);
            self.button.setTarget(None);
        }
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status);
    }
}
