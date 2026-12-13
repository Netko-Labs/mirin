//! The engine's text-only Linux paste API cannot publish several targets.
//! Select the active display on the foreground executor. Data offers use
//! dedicated protocol connections, never a sumi window or its event queue.
use std::{
    hash::{BuildHasher, RandomState},
    io::Read,
    os::fd::AsFd,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use sumi::AsyncApp;
use wl_clipboard_rs::{copy, paste};

use super::{DesktopError, Format, Transfer, MAX_TEXT};
#[path = "x11.rs"]
mod x11;

type Result<T> = std::result::Result<T, DesktopError>;

pub(super) async fn run(transfer: Transfer, cx: &mut AsyncApp) -> Result<Option<Vec<u8>>> {
    let display = cx.update(|app| app.compositor_name());
    match (display, transfer) {
        ("X11", Transfer::Read(format)) => {
            let read = x11::Client::new()?.request(format)?;
            cx.background_executor()
                .spawn(async move { read.receive() })
                .await
        }
        ("Wayland", Transfer::Read(format)) => {
            let mime = match format {
                Format::Html => "text/html",
                Format::Png => "image/png",
            };
            let Some(pipe) = request(mime)? else {
                return Ok(None);
            };
            cx.background_executor()
                .spawn(async move { read_pipe(pipe, format.limit()).map(Some) })
                .await
        }
        ("X11", write) => {
            x11::Client::new()?.publish(write, Offer::reserve()?)?;
            Ok(None)
        }
        ("Wayland", write) => {
            set_wayland(formatted_sources(write)?, cx).await?;
            Ok(None)
        }
        _ => Err(DesktopError::Unsupported),
    }
}

fn failed<E>(_: E) -> DesktopError {
    DesktopError::Failed
}

// An offer lives until the next owner replaces it. A hostile consumer may
// hold a transfer open. Limit outstanding sources, including retiring ones.
static OFFERS: AtomicUsize = AtomicUsize::new(0);
struct Offer;

impl Offer {
    fn reserve() -> Result<Self> {
        OFFERS
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |active| {
                (active < 4).then_some(active + 1)
            })
            .map(|_| Self)
            .map_err(|_| DesktopError::Unavailable)
    }

    fn serve(self, serve: impl FnOnce() + Send + 'static) -> Result<()> {
        thread::Builder::new()
            .name("mirin-clipboard".into())
            .spawn(move || {
                serve();
                drop(self);
            })
            .map(|_| ())
            .map_err(failed)
    }
}

impl Drop for Offer {
    fn drop(&mut self) {
        OFFERS.fetch_sub(1, Ordering::Relaxed);
    }
}

fn wait(fd: &impl AsFd, until: Instant) -> Result<()> {
    let remaining = until
        .checked_duration_since(Instant::now())
        .ok_or(DesktopError::Failed)?;
    let timeout = Timespec::try_from(remaining).map_err(failed)?;
    let mut fds = [PollFd::new(fd, PollFlags::IN)];
    if poll(&mut fds, Some(&timeout)).map_err(failed)? == 0 {
        return Err(DesktopError::Failed);
    }
    Ok(())
}

// A deferred host has no keyboard focus and may lack a wl_data_offer.
// Use only the ordinary selection and known plain text representations.
pub(super) async fn read_text(cx: &AsyncApp) -> Result<Option<String>> {
    for mime in ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"] {
        let pipe = match request(mime) {
            Ok(Some(pipe)) => pipe,
            Ok(None) => continue,
            Err(DesktopError::Unsupported | DesktopError::Unavailable) => return Ok(None),
            Err(error) => return Err(error),
        };
        return cx
            .background_executor()
            .spawn(async move {
                let bytes = read_pipe(pipe, MAX_TEXT)?;
                String::from_utf8(bytes).map(Some).map_err(failed)
            })
            .await;
    }
    Ok(None)
}

fn request(mime: &str) -> Result<Option<impl AsFd + Read + Send>> {
    match paste::get_contents(
        paste::ClipboardType::Regular,
        paste::Seat::Unspecified,
        paste::MimeType::Specific(mime),
    ) {
        Ok((pipe, _)) => Ok(Some(pipe)),
        Err(paste::Error::ClipboardEmpty | paste::Error::NoMimeType) => Ok(None),
        Err(paste::Error::MissingProtocol { .. }) => Err(DesktopError::Unsupported),
        Err(_) => Err(DesktopError::Unavailable),
    }
}

fn read_pipe(mut pipe: impl AsFd + Read, limit: usize) -> Result<Vec<u8>> {
    let until = Instant::now() + Duration::from_secs(5);
    let mut bytes = Vec::new();
    let mut buffer = [0; 16384];
    loop {
        wait(&pipe, until)?;
        let n = pipe.read(&mut buffer).map_err(failed)?;
        if n == 0 {
            return Ok(bytes);
        }
        if bytes.len() + n > limit {
            return Err(DesktopError::Failed);
        }
        bytes.extend_from_slice(&buffer[..n]);
    }
}

fn source(bytes: Vec<u8>, mime_type: copy::MimeType) -> copy::MimeSource {
    copy::MimeSource {
        source: copy::Source::Bytes(bytes.into_boxed_slice()),
        mime_type,
    }
}

pub(super) async fn write_text(text: &str, cx: &AsyncApp) -> Result<()> {
    // Without keyboard or pointer input, sumi has no serial to offer a
    // selection. Compositors with data control can still accept the copy.
    set_wayland(
        vec![source(text.as_bytes().to_vec(), copy::MimeType::Text)],
        cx,
    )
    .await
}

async fn set_wayland(sources: Vec<copy::MimeSource>, cx: &AsyncApp) -> Result<()> {
    let marker = publish(sources, Offer::reserve()?)?;
    // prepare_copy_multi queues the selection. Its serving thread
    // flushes it later. Wait for this exact offer before acknowledging
    // the copy, even when two consecutive copies use the same format.
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match paste::get_mime_types(paste::ClipboardType::Regular, paste::Seat::Unspecified) {
            Ok(types) if types.contains(&marker) => break,
            Ok(_) | Err(paste::Error::ClipboardEmpty) if Instant::now() < deadline => {
                cx.background_executor()
                    .timer(Duration::from_millis(5))
                    .await;
            }
            _ => return Err(DesktopError::Failed),
        }
    }
    Ok(())
}

fn formatted_sources(transfer: Transfer) -> Result<Vec<copy::MimeSource>> {
    Ok(match transfer {
        Transfer::WriteHtml { html, text } => vec![
            // The first text source supplies all plain text aliases.
            source(text.into_bytes(), copy::MimeType::Text),
            source(
                html.into_bytes(),
                copy::MimeType::Specific("text/html".into()),
            ),
        ],
        Transfer::WriteImage(png) => {
            vec![source(png, copy::MimeType::Specific("image/png".into()))]
        }
        Transfer::Read(_) => return Err(DesktopError::Invalid),
    })
}

fn publish(mut sources: Vec<copy::MimeSource>, slot: Offer) -> Result<String> {
    // An empty, opaque marker lets us observe publication without reading
    // clipboard content or including user data in a MIME type.
    let nonce = RandomState::new().hash_one(());
    let marker = format!("application/x-mirin-copy-{nonce:016x}");
    sources.push(source(Vec::new(), copy::MimeType::Specific(marker.clone())));
    let mut options = copy::Options::new();
    options.foreground(true);
    let offer = options
        .prepare_copy_multi(sources)
        .map_err(|error| match error {
            copy::Error::MissingProtocol { .. } => DesktopError::Unsupported,
            _ => DesktopError::Unavailable,
        })?;
    slot.serve(move || {
        let _ = offer.serve();
    })?;
    Ok(marker)
}
