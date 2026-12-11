// mirin: dashi-chrome-v1's wire is frozen. A message's opcode is its place in
// the XML, and a compositor or an app built from an older copy keeps the old
// numbers: a new request or event goes after the last one, never between.
// Version 5 put untint_pane before clear, and Dashi read an older app's clear
// as untint_pane, a protocol error that closed the app's windows (Dashi
// decisions.md D1610).

/// Each interface's messages in the order they shipped (their opcodes).
const SHIPPED: [(&str, &str, &[&str]); 5] = [
    (
        "dashi_chrome_manager_v1",
        "request",
        &["destroy", "get_chrome", "get_glass"],
    ),
    (
        "dashi_chrome_v1",
        "request",
        &[
            "destroy",
            "set_style",
            "set_controls_visible",
            "set_controls_origin",
        ],
    ),
    ("dashi_chrome_v1", "event", &["controls"]),
    (
        "dashi_glass_v1",
        "request",
        &["destroy", "add_pane", "cut_pane", "clear", "untint_pane"],
    ),
    ("dashi_glass_v1", "event", &["drawing", "tone"]),
];

/// The names of `interface`'s messages of `kind` ("request" or "event"), in
/// the order the XML has them.
fn messages(xml: &str, interface: &str, kind: &str) -> Vec<String> {
    let start = xml
        .find(&format!("<interface name=\"{interface}\""))
        .unwrap_or_else(|| panic!("{interface} is not in the XML"));
    let body = &xml[start..];
    let body = &body[..body.find("</interface>").unwrap_or(body.len())];
    let tag = format!("<{kind} name=\"");
    body.match_indices(&tag)
        .filter_map(|(at, _)| {
            let name = &body[at + tag.len()..];
            name.find('"').map(|end| name[..end].to_owned())
        })
        .collect()
}

#[test]
fn every_message_keeps_the_place_it_shipped_in() {
    let xml = include_str!("../../../../protocols/dashi-chrome-v1.xml");
    for (interface, kind, shipped) in SHIPPED {
        let now = messages(xml, interface, kind);
        assert!(
            now.len() >= shipped.len() && now[..shipped.len()] == *shipped,
            "{interface}'s {kind}s moved on the wire: shipped {shipped:?}, now {now:?}"
        );
    }
}
