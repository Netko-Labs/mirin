use serde_json::{json, Value};
use sumi::TestAppContext;

use super::*;

fn parse(value: Value) -> DesktopRequest {
    DesktopRequest::parse(&json!({"desktop": value}).to_string()).unwrap()
}

#[test]
fn only_a_single_positive_safe_id_can_name_a_request() {
    for id in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!(wire::MAX_ID + 1),
        json!("1"),
    ] {
        let line = json!({"desktop":{"id":id,"op":"focus"}});
        assert!(DesktopRequest::parse(&line.to_string()).is_err());
    }
    assert!(DesktopRequest::parse(r#"{"desktop":{"id":1,"id":2,"op":"focus"}}"#).is_err());
    assert!(parse(json!({"id":wire::MAX_ID,"op":"focus"})).op.is_ok());
}

#[test]
fn malformed_operations_keep_their_id_without_triggering_side_effects() {
    for request in [
        json!({"id":1,"op":"unknown"}),
        json!({"id":1,"op":"setAlwaysOnTop","enabled":1}),
        json!({"id":1,"op":"setAlwaysOnTop"}),
        json!({"id":1,"op":"windowBounds","x":1}),
        json!({"id":1,"op":"focus","extra":true}),
        json!({"id":1,"op":"openDialog","directory":false}),
        json!({"id":1,"op":"openDialog","directory":0,"multiple":1}),
        json!({"id":1,"op":"preventIdleSleep","enabled":1}),
        json!({"id":1,"op":"notify","title":" ","body":""}),
        json!({"id":1,"op":"notifyAction","title":"a","body":"\0"}),
        json!({"id":1,"op":"confirm","message":"   ","detail":""}),
        json!({"id":1,"op":"idleSeconds","extra":true}),
        json!({"id":1,"op":"setBadge","count":-1}),
        json!({"id":1,"op":"setBadge"}),
        json!({"id":1,"op":"writeText","text":"a\0b"}),
        json!({"id":1,"op":"openPath","path":"../relative"}),
    ] {
        let parsed = parse(request.clone());
        assert_eq!(parsed.id, 1);
        assert_eq!(parsed.op, Err(DesktopError::Invalid), "{request}");
    }
    let duplicate = r#"{"desktop":{"id":1,"op":"focus","op":"minimize"}}"#;
    assert_eq!(
        DesktopRequest::parse(duplicate).unwrap().op,
        Err(DesktopError::Invalid)
    );
}

#[test]
fn external_links_are_absolute_web_urls_without_credentials() {
    let open = |url: &str| parse(json!({"id":9,"op":"openExternal","url":url})).op;
    for bad in [
        "mailto:test@example.com",
        "https:example.org",
        "http:///example.org",
        "https://alice:pass@example.org",
        "file:///tmp/file",
        "https://example.org/\na",
        "https://example.org\\other",
        "https://example.org/a b",
    ] {
        assert_eq!(open(bad), Err(DesktopError::Invalid), "{bad}");
    }
    assert_eq!(
        open("HTTPS://EXAMPLE.ORG"),
        Ok(Operation::OpenExternal {
            url: "https://example.org/".into()
        })
    );
}

#[test]
fn save_dialog_requires_directory_and_one_file_name() {
    let directory = if cfg!(windows) { r"C:\docs" } else { "/docs" };
    let save =
        |name: &str| parse(json!({"id":7,"op":"saveDialog","directory":directory,"name":name})).op;
    for bad in [
        "", "  ", ".", "..", "a/b", "a\\b", "a:b", "a\0b", "a\u{85}b",
    ] {
        assert_eq!(save(bad), Err(DesktopError::Invalid), "{bad:?}");
    }
    assert!(save("Résumé 1.md").is_ok());
}

#[sumi::test]
async fn a_hidden_host_answers_clipboard_and_rejects_window_requests(cx: &mut TestAppContext) {
    let mut desktop = Desktop::default();
    let (tx, rx) = std::sync::mpsc::channel();
    for command in [
        json!({"id":2, "op":"writeText", "text":"α\nβ"}),
        json!({"id":9, "op":"readText"}),
        json!({"id":8, "op":"focus"}),
        json!({"id":5, "op":"openDialog", "directory":true, "multiple":true}),
        json!({"id":3, "op":"writeText", "text":1}),
        json!({"id":6, "op":"displays"}),
        json!({"id":7, "op":"windowBounds"}),
        json!({"id":10,"op":"setAlwaysOnTop","enabled":true}),
        json!({"id":11,"op":"setWindowBounds","bounds":{"displayId":0,"x":0,"y":0,"width":700,"height":500}}),
    ] {
        desktop
            .dispatch(parse(command), None, tx.clone(), &mut cx.to_async())
            .await;
    }
    let replies: Vec<Value> = rx
        .try_iter()
        .map(|event| match event.kind {
            EventKind::Desktop(reply) => json!(reply),
            other => panic!("unexpected event {other:?}"),
        })
        .collect();
    assert_eq!(replies.len(), 9);
    for (reply, id) in replies[6..].iter().zip([7, 10, 11]) {
        assert_eq!(*reply, json!({"id":id,"error":"unavailable"}));
    }
    assert_eq!(replies[0], json!({"id":2,"result":null}));
    assert_eq!(replies[1], json!({"id":9,"result":"α\nβ"}));
    assert_eq!(replies[2], json!({"id":8,"error":"unavailable"}));
    assert_eq!(replies[3], json!({"id":5,"error":"unavailable"}));
    assert_eq!(replies[4], json!({"id":3,"error":"invalid"}));
    let display = &replies[5]["result"][0];
    assert!(display["width"].as_f64().unwrap() > 0.0);
    assert_eq!(display["workArea"]["width"], display["width"]);
    assert!(display.get("scale").unwrap().is_null());
}

#[sumi::test]
async fn overlapping_pickers_fail_without_replacing_the_active_request(cx: &mut TestAppContext) {
    use crate::{events::EventSender, patch::Document, sim::LayoutMap};

    let (tx, rx) = std::sync::mpsc::channel();
    let layout = LayoutMap::default();
    let (view_events, _) = std::sync::mpsc::channel();
    let events = EventSender::new(view_events, layout.clone());
    let tree = crate::parse_tree(r#"{"type":"view","props":{"id":"root"}}"#).unwrap();
    let window =
        cx.add_window(|_, cx| RootView::new(Document::new(tree), false, events, layout, cx));
    let mut desktop = Desktop::default();
    // The test platform only virtualizes sumi's own prompts. Don't contact a
    // real session bus from the test executor on Linux.
    #[cfg(target_os = "linux")]
    desktop.picker_open.set(true);
    #[cfg(not(target_os = "linux"))]
    {
        let open = parse(json!({"id":1,"op":"openDialog","directory":true,"multiple":false}));
        desktop
            .dispatch(open, Some(window), tx.clone(), &mut cx.to_async())
            .await;
    }
    let dir = if cfg!(windows) { r"C:\docs" } else { "/docs" };
    for command in [
        json!({"id":4,"op":"confirm","message":"Discard?","detail":""}),
        json!({"id":2,"op":"saveDialog","directory":dir,"name":"two.txt"}),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        json!({"id":3,"op":"captureScreenshot"}),
    ] {
        desktop
            .dispatch(
                parse(command.clone()),
                Some(window),
                tx.clone(),
                &mut cx.to_async(),
            )
            .await;
        let EventKind::Desktop(reply) = rx.try_recv().unwrap().kind else {
            panic!("expected desktop reply")
        };
        assert_eq!(
            json!(reply),
            json!({"id":command["id"],"error":"unavailable"})
        );
        assert!(desktop.picker_open.get());
    }
    #[cfg(not(target_os = "linux"))]
    {
        cx.run_until_parked();
        cx.simulate_path_prompt_response(|options| {
            assert!(options.directories);
            assert!(!options.files);
            assert!(!options.multiple);
            None
        });
        cx.run_until_parked();
        assert!(!desktop.picker_open.get());
        let EventKind::Desktop(reply) = rx.try_recv().unwrap().kind else {
            panic!("expected desktop reply")
        };
        assert_eq!(json!(reply), json!({"id":1,"result":null}));
    }
}

#[test]
fn invalid_and_missing_values_never_clear_progress_or_tray_items() {
    for request in [
        json!({"id":1,"op":"setProgress"}),
        json!({"id":1,"op":"setProgress","value":-0.1}),
        json!({"id":1,"op":"setProgress","value":1.01}),
        json!({"id":1,"op":"setProgress","value":false}),
        json!({"id":1,"op":"setTray"}),
        json!({"id":1,"op":"setTray","tray":{"title":"App","tooltip":"Tip","icon":"../bad"}}),
        json!({"id":1,"op":"setTray","tray":["App","mirin","Tip"]}),
    ] {
        assert_eq!(
            parse(request.clone()).op,
            Err(DesktopError::Invalid),
            "{request}"
        );
    }
    for request in [
        json!({"id":1,"op":"setProgress","value":null}),
        json!({"id":1,"op":"setProgress","value":0.5}),
        json!({"id":1,"op":"setTray","tray":null}),
        json!({"id":1,"op":"setTray","tray":{"title":"App","tooltip":"Tip","icon":"mirin"}}),
        json!({"id":1,"op":"captureScreenshot"}),
    ] {
        assert!(parse(request.clone()).op.is_ok(), "{request}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_dock_and_status_item_reject_background_threads() {
    std::thread::spawn(|| {
        let mut dock = dock::Progress::default();
        assert_eq!(dock.set(Some(0.5)), Err(DesktopError::Unavailable));
        let mut tray = tray::Tray::default();
        let (tx, _) = std::sync::mpsc::channel();
        let request = parse(json!({"id":1, "op":"setTray", "tray":{
            "title":"Editor", "tooltip":"Open", "icon":"doc.text"
        }}));
        let Operation::SetTray { tray: options } = request.op.unwrap() else {
            panic!("expected a tray request");
        };
        assert_eq!(
            futures::executor::block_on(tray.set(options, tx)),
            Err(DesktopError::Unavailable)
        );
    })
    .join()
    .unwrap();
}

#[test]
fn shortcut_registrations_require_unique_ids_and_explicit_objects() {
    let command =
        |keys: Value| parse(json!({"id":99, "op":"setGlobalShortcuts", "shortcuts":keys})).op;
    for invalid in [
        json!([{"id":"app", "description":"One"},{"id":"app","description":"Two"}]),
        json!([{"id":"bad id","description":"One"}]),
        json!([{"id":"app","description":"One","trigger":null}]),
        json!([{"id":"app","description":"\n"}]),
        json!([["app", "One", "CTRL+A"]]),
    ] {
        assert_eq!(
            command(invalid.clone()),
            Err(DesktopError::Invalid),
            "{invalid}"
        );
    }
    assert!(command(json!([])).is_ok());
    assert!(command(json!([{"id":"open", "description":"Open app", "trigger":"CTRL+F2"}])).is_ok());
    assert!(command(json!([{"id":"open", "description":"Open app"}])).is_ok());
}

#[sumi::test]
async fn removing_global_shortcuts_always_replies(cx: &mut TestAppContext) {
    let mut desktop = Desktop::default();
    let (tx, rx) = std::sync::mpsc::channel();
    for id in [2, 7] {
        let clear = parse(json!({"id":id,"op":"setGlobalShortcuts","shortcuts":[]}));
        desktop
            .dispatch(clear, None, tx.clone(), &mut cx.to_async())
            .await;
    }
    cx.run_until_parked();
    for id in [2, 7] {
        let EventKind::Desktop(reply) = rx.try_recv().unwrap().kind else {
            panic!("expected desktop reply")
        };
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        assert_eq!(json!(reply), json!({"id":id,"result":[]}));
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        assert_eq!(json!(reply), json!({"id":id,"error":"unsupported"}));
    }
}
