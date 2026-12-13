//! XDG GlobalShortcuts on Linux. Bindings may require interactive approval.

use ashpd::desktop::{
    global_shortcuts::{GlobalShortcuts, NewShortcut},
    Session,
};
use futures::{
    channel::oneshot,
    future::{select, Either},
    StreamExt,
};

use super::*;
use crate::{desktop::linux::portal_error, EventKind};

pub(super) struct Listener {
    cancel: oneshot::Sender<()>,
    closed: oneshot::Receiver<Result<(), DesktopError>>,
}

pub(super) fn listen(
    previous: Option<Listener>,
    keys: Vec<Shortcut>,
    events: Sender<NativeUiEvent>,
    cx: &AsyncApp,
    answer: impl FnOnce(Result<Payload, DesktopError>) + 'static,
) -> Listener {
    let (stop, cancel) = oneshot::channel();
    let (finish, closed) = oneshot::channel();
    cx.spawn(async move |_| {
        if let Some(old) = previous {
            let _ = old.cancel.send(());
            if old.closed.await != Ok(Ok(())) {
                answer(Err(DesktopError::Unavailable));
                let _ = finish.send(Ok(()));
                return;
            }
        }
        if keys.is_empty() {
            answer(Ok(Payload::Shortcuts(Vec::new())));
            let _ = finish.send(Ok(()));
            return;
        }
        let closed = run(keys, cancel, &events, answer).await;
        let _ = finish.send(closed);
    })
    .detach();
    Listener {
        cancel: stop,
        closed,
    }
}

async fn run(
    keys: Vec<Shortcut>,
    cancel: oneshot::Receiver<()>,
    events: &Sender<NativeUiEvent>,
    answer: impl FnOnce(Result<Payload, DesktopError>),
) -> Result<(), DesktopError> {
    let start = async {
        let portal = GlobalShortcuts::new().await?;
        let session = portal.create_session(Default::default()).await?;
        Ok((portal, session))
    };
    let (portal, session) = match start.await {
        Ok(pair) => pair,
        Err(error) => {
            answer(Err(portal_error(error)));
            return Ok(());
        }
    };
    // A stopped session must still resolve the original request if the
    // registration dialog was waiting for permission when replaced.
    let mut answer = Some(answer);
    let result = match select(
        cancel,
        Box::pin(receive(&portal, &session, keys, events, &mut answer)),
    )
    .await
    {
        Either::Left(_) => Err(DesktopError::Unavailable),
        Either::Right((result, _)) => result,
    };
    match result {
        Ok(()) => Ok(()), // The portal closed the session.
        Err(error) => {
            if let Some(reply) = answer {
                reply(Err(error));
            }
            session.close().await.map_err(portal_error)
        }
    }
}

async fn receive(
    portal: &GlobalShortcuts,
    session: &Session<GlobalShortcuts>,
    keys: Vec<Shortcut>,
    events: &Sender<NativeUiEvent>,
    answer: &mut Option<impl FnOnce(Result<Payload, DesktopError>)>,
) -> Result<(), DesktopError> {
    // Session serializes to its object path. ashpd keeps the accessor private.
    let path = serde_json::to_value(session).map_err(|_| DesktopError::Failed)?;
    let path = path.as_str().ok_or(DesktopError::Failed)?;
    let mut activations = Box::pin(portal.receive_activated().await.map_err(portal_error)?);
    let mut closed = Box::pin(session.receive_closed().await.map_err(portal_error)?);
    let requested: Vec<_> = keys
        .iter()
        .map(|key| {
            NewShortcut::new(&key.id, &key.description).preferred_trigger(key.trigger.as_deref())
        })
        .collect();
    let reply = portal
        .bind_shortcuts(session, &requested, None, Default::default())
        .await
        .and_then(|request| request.response())
        .map_err(portal_error)?;
    let mut bound = Vec::new();
    let mut ids = HashSet::new();
    for item in reply.shortcuts() {
        if !keys.iter().any(|k| k.id == item.id()) {
            continue;
        }
        if !ids.insert(item.id()) || item.trigger_description().contains(char::is_control) {
            return Err(DesktopError::Failed);
        }
        bound.push(BoundShortcut {
            id: item.id().to_owned(),
            trigger: item.trigger_description().to_owned(),
        });
    }
    if let Some(reply) = answer.take() {
        reply(Ok(Payload::Shortcuts(bound)));
    }
    loop {
        let event = match select(closed.next(), activations.next()).await {
            Either::Left(_) => return Ok(()),
            Either::Right((None, _)) => return Err(DesktopError::Unavailable),
            Either::Right((Some(signal), _)) => signal,
        };
        if event.session_handle().as_str() != path || !ids.contains(event.shortcut_id()) {
            continue;
        }
        if events
            .send(NativeUiEvent {
                node_id: "root".into(),
                kind: EventKind::GlobalShortcut {
                    id: event.shortcut_id().to_owned(),
                },
                bounds: None,
            })
            .is_err()
        {
            return Err(DesktopError::Unavailable);
        }
    }
}
