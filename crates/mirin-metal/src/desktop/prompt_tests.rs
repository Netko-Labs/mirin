use super::*;
use crate::{events::EventSender, patch::Document, sim::LayoutMap};
use serde_json::json;

#[sumi::test]
async fn confirmation_is_local_and_cancel_never_approves(cx: &mut sumi::TestAppContext) {
    let (tx, rx) = std::sync::mpsc::channel();
    let layout = LayoutMap::default();
    let events = EventSender::new(tx.clone(), layout.clone());
    let tree = crate::parse_tree(r#"{"type":"view","props":{"id":"root"}}"#).unwrap();
    let window =
        cx.add_window(|_, cx| RootView::new(Document::new(tree), false, events, layout, cx));
    let mut desktop = Desktop::default();
    for (button, result) in [("Cancel", false), ("OK", true)] {
        let request = DesktopRequest::parse(&json!({"desktop":{"id":1,"op":"confirm","message":"Discard edits?","detail":"Only this window"}}).to_string()).unwrap();
        desktop
            .dispatch(request, Some(window), tx.clone(), &mut cx.to_async())
            .await;
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        assert!(desktop.picker_open.get());
        assert!(!Desktop::default().picker_open.get());
        cx.simulate_prompt_answer(button);
        cx.run_until_parked();
        assert!(!desktop.picker_open.get());
        let reply = rx.try_iter().find_map(|event| match event.kind {
            EventKind::Desktop(reply) => Some(reply),
            _ => None,
        });
        assert_eq!(json!(reply), json!({"id":1,"result":result}));
    }
}
