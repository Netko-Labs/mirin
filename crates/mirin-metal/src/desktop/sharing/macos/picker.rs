use super::{wait, AsyncApp, Completion, DesktopError};
use objc2::{
    define_class, extern_protocol, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
    AnyThread, DefinedClass, Message,
};
use objc2_foundation::{NSObject, NSObjectProtocol};
use std::time::Duration;

pub(super) struct Window(Retained<AnyObject>);

impl Window {
    pub(super) fn filter(&self) -> &AnyObject {
        &self.0
    }
}

// SAFETY: The picker supplies an immutable SCContentFilter. Its only crossing
// is the retained selection from the system callback to the foreground task.
unsafe impl Send for Window {}

extern_protocol!(
    /// # Safety
    /// Implement all three required selectors with the signatures declared
    /// in ScreenCaptureKit/SCContentSharingPicker.h and tolerate callbacks
    /// from arbitrary framework queues.
    #[allow(
        clippy::missing_safety_doc,
        reason = "extern_protocol expands the documented trait through a nested macro"
    )]
    unsafe trait SCContentSharingPickerObserver: NSObjectProtocol {}
);

define_class!(
    // SAFETY: NSObject has no additional subclass invariants. The only ivar
    // is a synchronized oneshot sender, safe from any callback queue.
    #[unsafe(super(NSObject))]
    #[ivars = Completion<Option<Window>>]
    struct MirinSharingObserver;

    // SAFETY: NSObject provides the protocol's required methods.
    unsafe impl NSObjectProtocol for MirinSharingObserver {}

    // SAFETY: The observer implements all three required protocol methods.
    unsafe impl SCContentSharingPickerObserver for MirinSharingObserver {
        #[unsafe(method(contentSharingPicker:didCancelForStream:))]
        fn cancel(&self, _picker: &AnyObject, stream: Option<&AnyObject>) {
            if stream.is_none() { self.ivars().finish(Ok(None)); }
        }

        #[unsafe(method(contentSharingPicker:didUpdateWithFilter:forStream:))]
        fn selected(&self, _picker: &AnyObject, filter: &AnyObject, stream: Option<&AnyObject>) {
            if stream.is_none() { self.ivars().finish(Ok(Some(Window(filter.retain())))); }
        }

        #[unsafe(method(contentSharingPickerStartDidFailWithError:))]
        fn failed(&self, _error: &AnyObject) {
            self.ivars().finish(Err(DesktopError::Failed));
        }
    }
);

struct Picker {
    picker: Retained<AnyObject>,
    original: Retained<AnyObject>,
    observer: Retained<MirinSharingObserver>,
}

impl Drop for Picker {
    fn drop(&mut self) {
        // SAFETY: All three objects are retained until cleanup completes on
        // the host's foreground executor, including cancellation and expiry.
        unsafe {
            let _: () = msg_send![&*self.picker, removeObserver: &*self.observer];
            let _: () = msg_send![&*self.picker, setActive: false];
            let _: () = msg_send![&*self.picker, setDefaultConfiguration: &*self.original];
        }
    }
}

pub(super) async fn choose(cx: &mut AsyncApp) -> Result<Option<Window>, DesktopError> {
    let class = AnyClass::get(c"SCContentSharingPicker").ok_or(DesktopError::Unsupported)?;
    let config =
        AnyClass::get(c"SCContentSharingPickerConfiguration").ok_or(DesktopError::Unsupported)?;
    let (tx, rx) = Completion::pair();
    let allocated = MirinSharingObserver::alloc().set_ivars(tx);
    // SAFETY: Only run after loading the macOS 14+ system framework, on
    // the main thread. All selectors and argument types follow its picker
    // header. Reject another owner's active picker instead of modifying it.
    let guard = unsafe {
        let picker: Retained<AnyObject> = msg_send![class, sharedPicker];
        let active: bool = msg_send![&*picker, isActive];
        if active {
            return Err(DesktopError::Unavailable);
        }
        let original: Retained<AnyObject> = msg_send![&*picker, defaultConfiguration];
        let observer: Retained<MirinSharingObserver> = msg_send![super(allocated), init];
        let settings: Retained<AnyObject> = msg_send![config, new];
        // SCContentSharingPickerModeSingleWindow
        let _: () = msg_send![&*settings, setAllowedPickerModes: 1usize];
        let _: () = msg_send![&*settings, setAllowsChangingSelectedContent: false];
        let _: () = msg_send![&*picker, setDefaultConfiguration: &*settings];
        let _: () = msg_send![&*picker, addObserver: &*observer];
        let _: () = msg_send![&*picker, setActive: true];
        let _: () = msg_send![&*picker, present];
        Picker {
            picker,
            original,
            observer,
        }
    };
    let selection = wait(rx, Duration::from_secs(14 * 60), cx).await?;
    drop(guard);
    if let Some(window) = &selection {
        // SAFETY: Only the picker callback constructs Window from an
        // SCContentFilter. SCShareableContentStyleWindow has raw value 1.
        let style: isize = unsafe { msg_send![window.filter(), style] };
        if style != 1 {
            return Err(DesktopError::Failed);
        }
    }
    Ok(selection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{available, sel, ClassType};

    #[test]
    fn observer_matches_the_runtime_protocol_without_presenting_the_picker() {
        if !available!(macos = 14.0) {
            return;
        }
        objc2::rc::autoreleasepool(|_| {
            super::super::load_framework().unwrap();
            let class = MirinSharingObserver::class();
            for selector in [
                sel!(contentSharingPicker:didCancelForStream:),
                sel!(contentSharingPicker:didUpdateWithFilter:forStream:),
                sel!(contentSharingPickerStartDidFailWithError:),
            ] {
                assert!(class.instance_method(selector).is_some());
            }
        });
    }
}
