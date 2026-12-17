//! The desktop's clipboard and primary selection for a producer (a browser's
//! pages): what it copies is offered to other programs as its own MIME types,
//! through the window's seat with the serial of the person's last press or key
//! (`sumi::App::write_raw_selection`), and what it pastes is read from the
//! selection's owner into a pipe the producer gave. `docs/metal.md`,
//! "Embedded surfaces", has the messages.

use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::sync::Arc;

use sumi::{App, SelectionKind};

use super::protocol::{SELECTION_CLIPBOARD, SELECTION_PRIMARY};

/// The most types an offer carries.
pub(crate) const MAX_TYPES: usize = 64;
/// The longest MIME type an offer names.
pub(crate) const MAX_MIME: usize = 255;
/// The most bytes an offer's data takes, all types together.
pub(crate) const MAX_OFFER: u64 = 64 * 1024 * 1024;

/// What a producer asked of the clipboard, for the window's thread.
pub(crate) enum Request {
    Offer {
        selection: SelectionKind,
        entries: Vec<(String, Arc<[u8]>)>,
    },
    Read {
        selection: SelectionKind,
        mime: String,
        pipe: OwnedFd,
    },
    Types {
        selection: SelectionKind,
        pipe: OwnedFd,
    },
}

/// The selection a message's `selection` names; `None` for one it doesn't know.
pub(crate) fn selection(value: u32) -> Option<SelectionKind> {
    match value {
        SELECTION_CLIPBOARD => Some(SelectionKind::Clipboard),
        SELECTION_PRIMARY => Some(SelectionKind::Primary),
        _ => None,
    }
}

/// The message value for `selection`.
pub(crate) fn selection_value(selection: SelectionKind) -> u32 {
    match selection {
        SelectionKind::Clipboard => SELECTION_CLIPBOARD,
        SelectionKind::Primary => SELECTION_PRIMARY,
    }
}

/// The type a password manager marks a secret with, which clipboard histories
/// skip (KDE's, Dashi's).
pub(crate) const PASSWORD_HINT: &str = "x-kde-passwordManagerHint";

/// An offer's entries from its file: each a `u32` length and a MIME type, then
/// a `u32` length and its bytes, little-endian, to the end of the file. `None`
/// for a malformed one, one over the limits, or one naming a type twice. With
/// `secret`, `PASSWORD_HINT` is added as `secret` unless the producer gave it.
pub(crate) fn parse_offer(file: File, secret: bool) -> Option<Vec<(String, Arc<[u8]>)>> {
    let length = file.metadata().ok()?.len();
    if length > MAX_OFFER + (MAX_TYPES * (8 + MAX_MIME)) as u64 {
        return None;
    }
    // From the start, whatever the producer's offset (the descriptor shares it).
    let mut bytes = vec![0; length as usize];
    file.read_exact_at(&mut bytes, 0).ok()?;
    let mut rest = bytes.as_slice();
    let mut take = |count: usize| -> Option<&[u8]> {
        if rest.len() < count {
            return None;
        }
        let (head, tail) = rest.split_at(count);
        rest = tail;
        Some(head)
    };
    let mut entries: Vec<(String, Arc<[u8]>)> = Vec::new();
    while let Some(head) = take(4) {
        let mime_len = u32::from_le_bytes(head.try_into().ok()?) as usize;
        if mime_len == 0 || mime_len > MAX_MIME || entries.len() == MAX_TYPES {
            return None;
        }
        let mime = std::str::from_utf8(take(mime_len)?).ok()?;
        if !mime.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            || entries.iter().any(|(seen, _)| seen == mime)
        {
            return None;
        }
        let data_len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let data = take(data_len)?;
        entries.push((mime.to_owned(), Arc::from(data)));
    }
    // What was left wasn't a whole length.
    if !rest.is_empty() {
        return None;
    }
    if secret && !entries.iter().any(|(mime, _)| mime == PASSWORD_HINT) {
        entries.push((PASSWORD_HINT.to_owned(), Arc::from(&b"secret"[..])));
    }
    Some(entries)
}

/// Text's spellings, the most precise first: a producer that asks for
/// `text/plain` gets the first the owner offers.
const TEXT_TYPES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];

/// The type to read for `wanted` among `offered`: `wanted` itself, or for
/// `text/plain` text's best spelling; `None` when the owner has neither.
pub(crate) fn type_to_read<'a>(wanted: &'a str, offered: &'a [String]) -> Option<&'a str> {
    if offered.iter().any(|mime| mime == wanted) {
        return Some(wanted);
    }
    if wanted == "text/plain" {
        return TEXT_TYPES
            .into_iter()
            .find(|text| offered.iter().any(|mime| mime == text));
    }
    None
}

/// Serves `request`: an offer is published (whether it was is returned:
/// `Some(published)`), a read asks the owner to write into the pipe, and the
/// types are written into theirs off this thread.
pub(crate) fn serve(request: Request, cx: &mut App) -> Option<bool> {
    match request {
        Request::Offer { selection, entries } => Some(cx.write_raw_selection(selection, entries)),
        Request::Read {
            selection,
            mime,
            pipe,
        } => {
            let offered = cx.raw_selection_types(selection);
            // Nothing to read: the pipe closes here, empty.
            if let Some(mime) = type_to_read(&mime, &offered) {
                cx.receive_raw_selection(selection, mime, pipe);
            }
            None
        }
        Request::Types { selection, pipe } => {
            let mut list = cx.raw_selection_types(selection);
            list.truncate(MAX_TYPES);
            list.retain(|mime| mime.len() <= MAX_MIME && !mime.contains('\n'));
            let text = list.iter().fold(String::new(), |mut text, mime| {
                text.push_str(mime);
                text.push('\n');
                text
            });
            cx.background_executor()
                .spawn(async move {
                    let _ = File::from(pipe).write_all(text.as_bytes());
                })
                .detach();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(entries: &[(&str, &[u8])]) -> File {
        let mut file = tempfile::tempfile().unwrap();
        for (mime, data) in entries {
            file.write_all(&(mime.len() as u32).to_le_bytes()).unwrap();
            file.write_all(mime.as_bytes()).unwrap();
            file.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            file.write_all(data).unwrap();
        }
        file
    }

    #[test]
    fn an_offer_keeps_each_type_and_its_bytes() {
        let entries = parse_offer(
            offer(&[("text/plain", b"hi"), ("text/html", b"<b>hi</b>")]),
            false,
        )
        .unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "text/plain");
        assert_eq!(&*entries[1].1, b"<b>hi</b>");
        assert!(parse_offer(offer(&[]), false).unwrap().is_empty());
    }

    #[test]
    fn a_secret_says_so_to_clipboard_histories() {
        let entries = parse_offer(offer(&[("text/plain", b"pw")]), true).unwrap();
        assert_eq!(entries[1].0, PASSWORD_HINT);
        assert_eq!(&*entries[1].1, b"secret");
        // Given by the producer already: not twice.
        let given = parse_offer(
            offer(&[("text/plain", b"pw"), (PASSWORD_HINT, b"secret")]),
            true,
        )
        .unwrap();
        assert_eq!(given.len(), 2);
    }

    #[test]
    fn a_malformed_offer_is_refused() {
        // A type twice, an empty type, a control character.
        assert!(parse_offer(offer(&[("a/b", b"1"), ("a/b", b"2")]), false).is_none());
        assert!(parse_offer(offer(&[("", b"1")]), false).is_none());
        assert!(parse_offer(offer(&[("a/b\n", b"1")]), false).is_none());
        // Cut short.
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&9u32.to_le_bytes()).unwrap();
        file.write_all(b"text/").unwrap();
        assert!(parse_offer(file, false).is_none());
        // Too many types.
        let many: Vec<String> = (0..=MAX_TYPES).map(|i| format!("x/{i}")).collect();
        let entries: Vec<(&str, &[u8])> = many.iter().map(|m| (m.as_str(), &b""[..])).collect();
        assert!(parse_offer(offer(&entries), false).is_none());
    }

    #[test]
    fn text_is_read_in_the_owners_spelling() {
        let offered = vec!["UTF8_STRING".to_owned(), "text/html".to_owned()];
        assert_eq!(type_to_read("text/plain", &offered), Some("UTF8_STRING"));
        assert_eq!(type_to_read("text/html", &offered), Some("text/html"));
        assert_eq!(type_to_read("image/png", &offered), None);
        let precise = vec![
            "text/plain".to_owned(),
            "text/plain;charset=utf-8".to_owned(),
        ];
        assert_eq!(type_to_read("text/plain", &precise), Some("text/plain"));
    }
}
