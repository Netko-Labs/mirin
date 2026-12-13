//! A single pasteboard item carries all representations of a copy.
use objc2::{runtime::ProtocolObject, MainThreadMarker};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeHTML, NSPasteboardTypePNG,
    NSPasteboardTypeString, NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSData, NSString};

use super::{DesktopError, Format, Transfer};

pub(super) fn run(transfer: Transfer) -> Result<Option<Vec<u8>>, DesktopError> {
    MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
    exchange(&NSPasteboard::generalPasteboard(), transfer)
}

fn exchange(board: &NSPasteboard, transfer: Transfer) -> Result<Option<Vec<u8>>, DesktopError> {
    // SAFETY: These are immutable pasteboard types provided by AppKit.
    let (html_type, text_type, png_type) = unsafe {
        (
            NSPasteboardTypeHTML,
            NSPasteboardTypeString,
            NSPasteboardTypePNG,
        )
    };
    let item = NSPasteboardItem::new();
    let prepared = match transfer {
        Transfer::Read(format) => {
            let kind = match format {
                Format::Html => html_type,
                Format::Png => png_type,
            };
            let Some(data) = board.dataForType(kind) else {
                return Ok(None);
            };
            if data.len() > format.limit() {
                return Err(DesktopError::Failed);
            }
            return Ok(Some(data.to_vec()));
        }
        Transfer::WriteHtml { html, text } => {
            item.setData_forType(&NSData::with_bytes(html.as_bytes()), html_type)
                && item.setString_forType(&NSString::from_str(&text), text_type)
        }
        Transfer::WriteImage(bytes) => item.setData_forType(&NSData::with_bytes(&bytes), png_type),
    };
    if !prepared {
        return Err(DesktopError::Failed);
    }
    let items = NSArray::from_slice(&[ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&*item)]);
    board.clearContents();
    board
        .writeObjects(&items)
        .then_some(None)
        .ok_or(DesktopError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_pasteboard_round_trip() {
        objc2::rc::autoreleasepool(|_| {
            let board = NSPasteboard::pasteboardWithUniqueName();
            let html = "<b>抹茶</b>";
            let text = "抹茶";
            exchange(
                &board,
                Transfer::WriteHtml {
                    html: html.into(),
                    text: text.into(),
                },
            )
            .unwrap();
            assert_eq!(
                exchange(&board, Transfer::Read(Format::Html))
                    .unwrap()
                    .unwrap(),
                html.as_bytes()
            );
            // SAFETY: AppKit's immutable plain text type is valid for the lifetime of the process.
            let fallback = board
                .stringForType(unsafe { NSPasteboardTypeString })
                .unwrap();
            assert_eq!(fallback.to_string(), text);
            let image = super::super::test_image();
            exchange(&board, Transfer::WriteImage(image.clone())).unwrap();
            assert_eq!(
                exchange(&board, Transfer::Read(Format::Png)).unwrap(),
                Some(image)
            );
            assert_eq!(
                exchange(&board, Transfer::Read(Format::Html)).unwrap(),
                None
            );
            // SAFETY: releaseGlobally has no arguments or return value. The board
            // was created with a unique name and is never accessed again.
            unsafe {
                let _: () = objc2::msg_send![&*board, releaseGlobally];
            }
        });
    }
}
