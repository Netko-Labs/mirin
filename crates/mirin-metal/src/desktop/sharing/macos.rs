//! Only the system picker can supply a filter. No desktop enumeration,
//! default display, application-supplied IDs or capture without a selection.
use std::{
    cell::RefCell,
    sync::Mutex,
    time::{Duration, Instant},
};

use futures::{
    channel::oneshot,
    future::{select, Either},
};
use objc2::{available, MainThreadMarker};
use objc2_foundation::{NSBundle, NSString};

use super::{AsyncApp, Cell, DesktopError, Operation, Payload, Rc};

mod frame;
mod picker;

const IDLE_LIMIT: Duration = Duration::from_secs(60);

struct Session {
    id: u64,
    window: picker::Window,
    last_used: Cell<Instant>,
}

#[derive(Clone, Default)]
pub(super) struct State {
    active: Rc<RefCell<Option<Rc<Session>>>>,
    reading: Rc<Cell<bool>>,
}

struct Busy(Rc<Cell<bool>>);

impl Busy {
    fn acquire(flag: Rc<Cell<bool>>) -> Result<Self, DesktopError> {
        if flag.replace(true) {
            return Err(DesktopError::Unavailable);
        }
        Ok(Self(flag))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl State {
    pub(super) async fn run(
        &self,
        op: Operation,
        request: u64,
        picker: Rc<Cell<bool>>,
        cx: &mut AsyncApp,
    ) -> Result<Payload, DesktopError> {
        MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
        match op {
            Operation::ShareWindow {} => {
                if self.active.borrow().is_some() {
                    return Err(DesktopError::Unavailable);
                }
                let _busy = Busy::acquire(picker)?;
                load_framework()?;
                let Some(window) = picker::choose(cx).await? else {
                    return Ok(Payload::Text(None));
                };
                let session = Rc::new(Session {
                    id: request,
                    window,
                    last_used: Cell::new(Instant::now()),
                });
                let weak = Rc::downgrade(&session);
                let active = Rc::downgrade(&self.active);
                *self.active.borrow_mut() = Some(session);
                // No frame loop. Expire forgotten or unacknowledged sessions,
                // retaining neither the desktop nor the selected filter.
                cx.spawn(async move |cx| {
                    let mut delay = IDLE_LIMIT;
                    loop {
                        cx.background_executor().timer(delay).await;
                        let (Some(shared), Some(owner)) = (weak.upgrade(), active.upgrade()) else {
                            return;
                        };
                        delay = IDLE_LIMIT.saturating_sub(shared.last_used.get().elapsed());
                        if delay.is_zero() {
                            owner
                                .borrow_mut()
                                .take_if(|current| Rc::ptr_eq(current, &shared));
                            return;
                        }
                    }
                })
                .detach();
                Ok(Payload::Text(Some(request.to_string())))
            }
            Operation::ShareFrame { session } => {
                let _busy = Busy::acquire(self.reading.clone())?;
                let selected = self
                    .active
                    .borrow()
                    .as_ref()
                    .filter(|s| s.id == session && s.last_used.get().elapsed() < IDLE_LIMIT)
                    .cloned()
                    .ok_or(DesktopError::Unavailable)?;
                selected.last_used.set(Instant::now());
                let image = frame::capture(&selected.window, cx).await;
                // Stop may have arrived while ScreenCaptureKit was working.
                if !self
                    .active
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| Rc::ptr_eq(s, &selected))
                {
                    return Err(DesktopError::Unavailable);
                }
                image.map(|bytes| Payload::Text(Some(bytes)))
            }
            Operation::StopSharing { session } => {
                let mut active = self.active.borrow_mut();
                if active.as_ref().is_some_and(|s| s.id != session) {
                    return Err(DesktopError::Unavailable);
                }
                active.take();
                Ok(Payload::Done)
            }
            _ => Err(DesktopError::Invalid),
        }
    }
}

fn load_framework() -> Result<(), DesktopError> {
    if !available!(macos = 14.0) {
        return Err(DesktopError::Unsupported);
    }
    // Loading at first use keeps the host runnable on systems predating
    // ScreenCaptureKit. Only load Apple's framework from the system volume.
    let path = NSString::from_str("/System/Library/Frameworks/ScreenCaptureKit.framework");
    let framework = NSBundle::bundleWithPath(&path).ok_or(DesktopError::Unsupported)?;
    // SAFETY: This is the fixed system bundle with matching platform ABI.
    if !unsafe { framework.load() } {
        return Err(DesktopError::Unsupported);
    }
    Ok(())
}

type ResultChannel<T> = oneshot::Receiver<Result<T, DesktopError>>;

// Callbacks can run on arbitrary framework queues. The channel only accepts
// the first reply and wakes the owning foreground task.
struct Completion<T>(Mutex<Option<oneshot::Sender<Result<T, DesktopError>>>>);

impl<T> Completion<T> {
    fn pair() -> (Self, ResultChannel<T>) {
        let (tx, rx) = oneshot::channel();
        (Self(Mutex::new(Some(tx))), rx)
    }

    fn finish(&self, result: Result<T, DesktopError>) {
        if let Some(sender) = self.0.lock().ok().and_then(|mut tx| tx.take()) {
            let _ = sender.send(result);
        }
    }
}

async fn wait<T>(
    rx: ResultChannel<T>,
    deadline: Duration,
    cx: &mut AsyncApp,
) -> Result<T, DesktopError> {
    match select(rx, Box::pin(cx.background_executor().timer(deadline))).await {
        Either::Left((result, _)) => result.map_err(|_| DesktopError::Unavailable)?,
        Either::Right(_) => Err(DesktopError::Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{runtime::AnyClass, sel};

    #[test]
    fn busy_is_released_on_drop_and_never_stolen() {
        let flag = Rc::new(Cell::new(false));
        let first = Busy::acquire(flag.clone()).unwrap();
        assert!(Busy::acquire(flag.clone()).is_err());
        assert!(flag.get());
        drop(first);
        assert!(!flag.get());
    }

    #[test]
    fn callback_is_one_shot_and_ignores_a_dropped_receiver() {
        let (tx, mut rx) = Completion::pair();
        tx.finish(Ok(2));
        tx.finish(Ok(3));
        assert_eq!(rx.try_recv().unwrap(), Some(Ok(2)));
        let (tx, rx) = Completion::pair();
        drop(rx);
        tx.finish(Ok(4));
    }

    #[test]
    fn system_classes_provide_the_expected_nonlinked_selectors() {
        if !available!(macos = 14.0) {
            assert_eq!(load_framework(), Err(DesktopError::Unsupported));
            return;
        }
        // Introspect the system classes without creating a picker, asking
        // for permission, selecting a source or making a capture request.
        objc2::rc::autoreleasepool(|_| {
            load_framework().unwrap();
            let picker = AnyClass::get(c"SCContentSharingPicker").unwrap();
            assert!(picker.class_method(sel!(sharedPicker)).is_some());
            assert!(picker.instance_method(sel!(present)).is_some());
            let config = AnyClass::get(c"SCContentSharingPickerConfiguration").unwrap();
            assert!(config
                .instance_method(sel!(setAllowedPickerModes:))
                .is_some());
            let manager = AnyClass::get(c"SCScreenshotManager").unwrap();
            assert!(manager
                .class_method(sel!(captureImageWithFilter:configuration:completionHandler:))
                .is_some());
        });
    }
}
