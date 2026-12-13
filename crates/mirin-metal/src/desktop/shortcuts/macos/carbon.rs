//! Minimal HIToolbox bindings. Carbon delivers registered hot keys to the
//! app's existing event loop, without a global keyboard monitor.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ffi::c_void,
    ptr::{null_mut, NonNull},
};

use objc2::MainThreadMarker;

use super::{Chord, DesktopError, NativeUiEvent, Sender};
use crate::EventKind;

const SIGNATURE: u32 = u32::from_be_bytes(*b"MrnK");
const NOT_HANDLED: i32 = -9874;
const EXCLUSIVE: u32 = 1;

// CarbonEvents.h and CarbonEventsCore.h both specify two-byte packing.
#[repr(C, packed(2))]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C, packed(2))]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type Handle = *mut c_void;
type Callback = unsafe extern "C" fn(Handle, Handle, Handle) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn InstallEventHandler(
        target: Handle,
        callback: Callback,
        count: usize,
        types: *const EventTypeSpec,
        data: Handle,
        handler: *mut Handle,
    ) -> i32;
    fn RemoveEventHandler(handler: Handle) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: HotKeyId,
        target: Handle,
        options: u32,
        key: *mut Handle,
    ) -> i32;
    fn UnregisterEventHotKey(key: Handle) -> i32;
    fn GetEventParameter(
        event: Handle,
        name: u32,
        desired: u32,
        actual: *mut u32,
        size: usize,
        written: *mut usize,
        out: Handle,
    ) -> i32;
}

struct Route {
    id: String,
    events: Sender<NativeUiEvent>,
}

// Never give Carbon a pointer into Rust state. Removed registrations can
// still have events queued, so their numeric IDs are never recycled.
thread_local! {
    static NEXT: Cell<u32> = const { Cell::new(1) };
    static ROUTES: RefCell<BTreeMap<u32, Route>> = const { RefCell::new(BTreeMap::new()) };
}

fn deliver(key: HotKeyId) -> i32 {
    let id = key.id;
    if key.signature != SIGNATURE {
        return NOT_HANDLED;
    }
    ROUTES
        .try_with(|routes| {
            let Ok(routes) = routes.try_borrow() else {
                return NOT_HANDLED;
            };
            let Some(route) = routes.get(&id) else {
                return NOT_HANDLED;
            };
            let _ = route.events.send(NativeUiEvent {
                node_id: "root".into(),
                kind: EventKind::GlobalShortcut {
                    id: route.id.clone(),
                },
                bounds: None,
            });
            0
        })
        .unwrap_or(NOT_HANDLED)
}

unsafe extern "C" fn pressed(_: Handle, event: Handle, _: Handle) -> i32 {
    std::panic::catch_unwind(|| {
        let mut key = HotKeyId {
            signature: 0,
            id: 0,
        };
        let mut written = 0;
        // SAFETY: HIToolbox owns the event for the duration of this callback.
        // Only a typed EventHotKeyID fits the provided output buffer.
        let status = unsafe {
            GetEventParameter(
                event,
                u32::from_be_bytes(*b"----"),
                u32::from_be_bytes(*b"hkid"),
                null_mut(),
                size_of::<HotKeyId>(),
                &mut written,
                (&raw mut key).cast(),
            )
        };
        if status == 0 && written == size_of::<HotKeyId>() {
            deliver(key)
        } else {
            NOT_HANDLED
        }
    })
    .unwrap_or(NOT_HANDLED)
}

// NonNull makes both owners thread-bound. Only install constructs a Handler.
pub(super) struct Handler {
    target: NonNull<c_void>,
    handler: NonNull<c_void>,
}

impl Handler {
    pub(super) fn install() -> Result<Self, DesktopError> {
        MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
        // SAFETY: On the main thread, the app target lives for the event loop.
        let target = NonNull::new(unsafe { GetApplicationEventTarget() })
            .ok_or(DesktopError::Unavailable)?;
        let kind = EventTypeSpec {
            class: u32::from_be_bytes(*b"keyb"),
            kind: 5, // kEventHotKeyPressed
        };
        let mut handler = null_mut();
        // SAFETY: Carbon copies this single event descriptor. The callback
        // has static lifetime, no user data and a writable output handle.
        let status = unsafe {
            InstallEventHandler(target.as_ptr(), pressed, 1, &kind, null_mut(), &mut handler)
        };
        if status != 0 {
            return Err(DesktopError::Unavailable);
        }
        Ok(Self {
            target,
            handler: NonNull::new(handler).ok_or(DesktopError::Failed)?,
        })
    }

    pub(super) fn register(&self, chord: Chord) -> Result<HotKey, DesktopError> {
        let id = NEXT.with(|next| {
            let id = next.get();
            next.set(id.checked_add(1).ok_or(DesktopError::Failed)?);
            Ok(id)
        })?;
        let key = HotKeyId {
            signature: SIGNATURE,
            id,
        };
        let mut handle = null_mut();
        // SAFETY: This main-thread handler has a live app target and a
        // validated chord. Carbon writes its registration into handle.
        let status = unsafe {
            RegisterEventHotKey(
                chord.code,
                chord.modifiers,
                key,
                self.target.as_ptr(),
                EXCLUSIVE,
                &mut handle,
            )
        };
        if status != 0 {
            return Err(DesktopError::Unavailable);
        }
        Ok(HotKey {
            id,
            handle: NonNull::new(handle).ok_or(DesktopError::Failed)?,
        })
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        // SAFETY: The sole owner removes its installed handler once on the UI thread.
        unsafe { RemoveEventHandler(self.handler.as_ptr()) };
    }
}

pub(super) struct HotKey {
    id: u32,
    handle: NonNull<c_void>,
}

impl HotKey {
    pub(super) fn route(&self, id: String, events: Sender<NativeUiEvent>) {
        ROUTES.with_borrow_mut(|routes| routes.insert(self.id, Route { id, events }));
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        ROUTES.with_borrow_mut(|routes| routes.remove(&self.id));
        // SAFETY: This uniquely owned registration belongs to the UI thread.
        unsafe { UnregisterEventHotKey(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_refuses_to_leave_the_ui_thread() {
        std::thread::spawn(|| {
            assert!(matches!(Handler::install(), Err(DesktopError::Unavailable)));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn only_registered_mirin_events_reach_the_host() {
        let (events, rx) = std::sync::mpsc::channel();
        ROUTES.with_borrow_mut(|routes| {
            routes.insert(
                7,
                Route {
                    id: "show".into(),
                    events,
                },
            )
        });
        let key = |signature| HotKeyId { signature, id: 7 };
        assert_eq!(deliver(key(0)), NOT_HANDLED);
        assert_eq!(deliver(key(SIGNATURE)), 0);
        ROUTES.with_borrow_mut(|routes| routes.remove(&7));
        assert_eq!(deliver(key(SIGNATURE)), NOT_HANDLED);
        let event = rx.try_recv().unwrap();
        assert!(matches!(event.kind, EventKind::GlobalShortcut { id } if id == "show"));
        assert!(rx.try_recv().is_err());
    }
}
