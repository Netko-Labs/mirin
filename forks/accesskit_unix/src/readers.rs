// mirin: this file is mirin's (see MIRIN.md): whether anything has read this
// application's tree, so that one nobody reads costs next to nothing.

//! Accessibility is on for the whole session once anything turns it on, and
//! stays on. An application then put its whole tree on the bus, and told the
//! bus of every node that came or went, whether or not anyone had ever asked
//! it anything.
//!
//! A program that calls `wait_for_readers` publishes only its windows and the
//! node with the keyboard (it asks `unread`) until something reads it: a
//! call to any of its objects (`Read`), or a registration for more than the
//! focus and windows (`listeners::only_focus`). The call waits: each window
//! is asked for its whole tree, and is answered once all are on the bus, so
//! a reader never sees the small one. From then on the application is as any
//! other, until accessibility is turned off.

use std::collections::HashMap;
use std::fmt::Write;
use std::future::poll_fn;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::task::{Poll, Waker};

use accesskit_atspi_common::{Event, ObjectEvent};
use async_trait::async_trait;
use atspi::State;
use zbus::message::{Header, Message as BusMessage};
use zbus::names::{InterfaceName, MemberName};
use zbus::object_server::{DispatchResult2, Interface, SignalEmitter};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, ObjectServer, fdo};

use crate::adapter::{Callback, Message};

/// Whole trees are published and every signal goes out.
const READ: u8 = 0;
/// Nothing has read the application yet.
const UNREAD: u8 = 1;
/// Something has, and the whole trees are on their way to the bus.
const OPENING: u8 = 2;

static STAGE: AtomicU8 = AtomicU8::new(READ);
static WAITS: AtomicBool = AtomicBool::new(false);
static WAITING: Mutex<Vec<Waker>> = Mutex::new(Vec::new());

/// Publish whole trees only once something reads them. The program then
/// asks `unread` before each update, and calls `Adapter::whole_tree_given`
/// after each update that carries a window's whole tree.
pub fn wait_for_readers() {
    WAITS.store(true, Ordering::Release);
}

/// Whether nothing reads this application: a window's node and the one with
/// the keyboard are all it needs to publish. Asked when something changed;
/// the registry is asked again meanwhile who listens, once in a while.
pub fn unread() -> bool {
    let unread = STAGE.load(Ordering::Acquire) == UNREAD;
    if unread && crate::listeners::due() {
        Callback::new().send_message(Message::AskListeners);
    }
    unread
}

/// A new connection to the bus, on which something listens for more than
/// the focus or not.
pub(crate) fn connected(only_focus: bool) {
    let waits = WAITS.load(Ordering::Acquire) && only_focus;
    STAGE.store(if waits { UNREAD } else { READ }, Ordering::Release);
    wake();
}

/// Something reads the application: whether the windows are to be asked for
/// their whole trees now.
pub(crate) fn begin() -> bool {
    STAGE
        .compare_exchange(UNREAD, OPENING, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

/// Every window's whole tree is on the bus.
pub(crate) fn opened() {
    let was = STAGE.compare_exchange(OPENING, READ, Ordering::AcqRel, Ordering::Acquire);
    if was.is_ok() {
        wake();
    }
}

fn wake() {
    let waiting = WAITING.lock().map(|mut waiting| std::mem::take(&mut *waiting));
    waiting.into_iter().flatten().for_each(Waker::wake);
}

fn is_read() -> bool {
    STAGE.load(Ordering::Acquire) == READ
}

/// Wait until the application's whole trees are on the bus, asking for them.
async fn read() {
    if is_read() {
        return;
    }
    Callback::new().send_message(Message::Read);
    poll_fn(|cx| {
        if let Ok(mut waiting) = WAITING.lock() {
            if is_read() {
                return Poll::Ready(());
            }
            waiting.push(cx.waker().clone());
            return Poll::Pending;
        }
        Poll::Ready(())
    })
    .await;
}

/// Whether `event` goes to the bus: while nothing has read the application,
/// only what `listeners::only_focus` lets a listener have asked for.
pub(crate) fn heard(event: &Event) -> bool {
    is_read() || tells_focus(event)
}

fn tells_focus(event: &Event) -> bool {
    match event {
        Event::Window { .. } => true,
        Event::Object { event, .. } => {
            matches!(
                event,
                ObjectEvent::StateChanged(State::Focused | State::Active, _)
            )
        }
        _ => false,
    }
}

/// An interface whose methods wait, called first, for the whole tree. An
/// object's properties are read through one too, `fdo::Properties`: a getter
/// must not wait, as zbus holds the tree of objects while it runs, and no
/// node could be added to it.
pub(crate) struct Read<I>(pub(crate) I);

fn after_reading(result: DispatchResult2<'_>) -> DispatchResult2<'_> {
    match result {
        DispatchResult2::Async(answer) if !is_read() => {
            DispatchResult2::Async(Box::pin(async move {
                read().await;
                answer.await
            }))
        }
        result => result,
    }
}

#[async_trait]
impl<I: Interface> Interface for Read<I> {
    fn name() -> InterfaceName<'static> {
        I::name()
    }

    fn spawn_tasks_for_methods(&self) -> bool {
        self.0.spawn_tasks_for_methods()
    }

    async fn get(
        &self,
        property: &str,
        server: &ObjectServer,
        connection: &Connection,
        header: Option<&Header<'_>>,
        emitter: &SignalEmitter<'_>,
    ) -> Option<fdo::Result<OwnedValue>> {
        self.0
            .get(property, server, connection, header, emitter)
            .await
    }

    async fn get_all(
        &self,
        server: &ObjectServer,
        connection: &Connection,
        header: Option<&Header<'_>>,
        emitter: &SignalEmitter<'_>,
    ) -> fdo::Result<HashMap<String, OwnedValue>> {
        self.0.get_all(server, connection, header, emitter).await
    }

    fn set<'call>(
        &'call self,
        property: &'call str,
        value: &'call Value<'_>,
        server: &'call ObjectServer,
        connection: &'call Connection,
        header: Option<&'call Header<'_>>,
        emitter: &'call SignalEmitter<'_>,
    ) -> DispatchResult2<'call> {
        self.0
            .set(property, value, server, connection, header, emitter)
    }

    async fn set_mut(
        &mut self,
        property: &str,
        value: &Value<'_>,
        server: &ObjectServer,
        connection: &Connection,
        header: Option<&Header<'_>>,
        emitter: &SignalEmitter<'_>,
    ) -> Option<fdo::Result<()>> {
        self.0
            .set_mut(property, value, server, connection, header, emitter)
            .await
    }

    fn call<'call>(
        &'call self,
        server: &'call ObjectServer,
        connection: &'call Connection,
        message: &'call BusMessage,
        name: MemberName<'call>,
    ) -> DispatchResult2<'call> {
        after_reading(self.0.call(server, connection, message, name))
    }

    fn call_mut<'call>(
        &'call mut self,
        server: &'call ObjectServer,
        connection: &'call Connection,
        message: &'call BusMessage,
        name: MemberName<'call>,
    ) -> DispatchResult2<'call> {
        after_reading(self.0.call_mut(server, connection, message, name))
    }

    fn introspect_to_writer(&self, writer: &mut dyn Write, level: usize) {
        self.0.introspect_to_writer(writer, level);
    }
}

/// A node goes up at `path` while nothing has read the application: its
/// properties wait for the whole tree as its methods do. (The application's
/// own object is whole already, and the registry sets its `Id`.)
pub(crate) async fn guard_properties(server: &ObjectServer, path: &str) -> zbus::Result<()> {
    if !is_read() {
        server.remove::<fdo::Properties, _>(path).await?;
        server.at(path, Read(fdo::Properties)).await?;
    }
    Ok(())
}
