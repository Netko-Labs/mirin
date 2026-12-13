//! Formatted clipboard operations. Only validated, owned bytes cross the native
//! boundary. Decode image rows off the UI thread before publishing a PNG.
use std::io::Cursor;

use base64::{engine::general_purpose::STANDARD, Engine};
use sumi::{AsyncApp, WindowHandle};

use super::{DesktopError, Operation, Payload};
use crate::window::RootView;

#[cfg(any(test, target_os = "windows"))]
mod cf_html;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

const MAX_TEXT: usize = 1024 * 1024;
const MAX_PNG: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy)]
enum Format {
    Html,
    Png,
}

impl Format {
    fn limit(self) -> usize {
        match self {
            Self::Html => MAX_TEXT,
            Self::Png => MAX_PNG,
        }
    }
}

enum Transfer {
    Read(Format),
    WriteHtml { html: String, text: String },
    WriteImage(Vec<u8>),
}

fn valid_text(value: &str) -> bool {
    value.len() <= MAX_TEXT && !value.contains('\0')
}

fn valid_png(bytes: &[u8]) -> Option<()> {
    if bytes.len() > MAX_PNG {
        return None;
    }
    let mut input = Cursor::new(bytes);
    let mut decoder = png::Decoder::new_with_limits(&mut input, png::Limits { bytes: MAX_PNG });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width > 8192
        || info.height > 8192
        || info.width * info.height > 16_777_216
        || info.animation_control.is_some()
    {
        return None;
    }
    // Never allocate an entire decompressed bitmap to validate the stream.
    while reader.next_row().ok()?.is_some() {}
    reader.finish().ok()?;
    drop(reader);
    (input.position() == bytes.len() as u64).then_some(())
}

fn prepare(op: Operation) -> Result<Transfer, DesktopError> {
    match op {
        Operation::ReadHtml {} => Ok(Transfer::Read(Format::Html)),
        Operation::ReadImage {} => Ok(Transfer::Read(Format::Png)),
        Operation::WriteHtml { html, text }
            if !html.is_empty() && valid_text(&html) && valid_text(&text) =>
        {
            Ok(Transfer::WriteHtml { html, text })
        }
        Operation::WriteImage { png } if png.len() <= MAX_PNG.div_ceil(3) * 4 => {
            let bytes = STANDARD.decode(png).map_err(|_| DesktopError::Invalid)?;
            valid_png(&bytes).ok_or(DesktopError::Invalid)?;
            Ok(Transfer::WriteImage(bytes))
        }
        _ => Err(DesktopError::Invalid),
    }
}

fn reply(format: Format, bytes: Option<Vec<u8>>) -> Result<Payload, DesktopError> {
    let Some(bytes) = bytes else {
        return Ok(Payload::Text(None));
    };
    let value = match format {
        Format::Html => String::from_utf8(bytes)
            .ok()
            .filter(|html| !html.is_empty() && valid_text(html))
            .ok_or(DesktopError::Failed)?,
        Format::Png => {
            valid_png(&bytes).ok_or(DesktopError::Failed)?;
            STANDARD.encode(bytes)
        }
    };
    Ok(Payload::Text(Some(value)))
}

pub(super) async fn read_text(cx: &mut AsyncApp) -> Result<Payload, DesktopError> {
    let text = cx.update(|app| app.read_from_clipboard().and_then(|item| item.text()));
    #[cfg(target_os = "linux")]
    let text = if text.is_none() && cx.update(|app| app.compositor_name() == "Wayland") {
        linux::read_text(cx).await?
    } else {
        text
    };
    if text.as_ref().is_some_and(|value| value.contains('\0')) {
        return Err(DesktopError::Failed);
    }
    Ok(Payload::Text(text))
}

pub(super) async fn write_text(text: String, cx: &mut AsyncApp) -> Result<Payload, DesktopError> {
    #[cfg(target_os = "linux")]
    if text.len() <= MAX_TEXT && cx.update(|app| app.compositor_name() == "Wayland") {
        match linux::write_text(&text, cx).await {
            Ok(()) => return Ok(Payload::Done),
            Err(DesktopError::Unsupported) => {}
            Err(error) => return Err(error),
        }
    }
    cx.update(|app| app.write_to_clipboard(sumi::ClipboardItem::new_string(text)));
    Ok(Payload::Done)
}

pub(super) async fn run(
    op: Operation,
    _window: Option<WindowHandle<RootView>>,
    cx: &mut AsyncApp,
) -> Result<Payload, DesktopError> {
    let transfer = cx
        .background_executor()
        .spawn(async move { prepare(op) })
        .await?;
    let read = match transfer {
        Transfer::Read(format) => Some(format),
        _ => None,
    };
    #[cfg(target_os = "macos")]
    let bytes = macos::run(transfer)?;
    #[cfg(target_os = "linux")]
    let bytes = linux::run(transfer, cx).await?;
    #[cfg(target_os = "windows")]
    let bytes = windows::run(transfer, _window, cx)?;
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let bytes = {
        let _ = transfer;
        Err::<Option<Vec<u8>>, _>(DesktopError::Unsupported)?
    };
    match read {
        None => Ok(Payload::Done),
        Some(format) => {
            cx.background_executor()
                .spawn(async move { reply(format, bytes) })
                .await
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
fn test_image() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[14, 32, 253, 128]).unwrap();
    writer.finish().unwrap();
    bytes
}
