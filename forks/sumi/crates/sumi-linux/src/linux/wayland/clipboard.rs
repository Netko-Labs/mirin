use std::{
    fs::File,
    io::{ErrorKind, Write},
    os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
    sync::Arc,
};

use calloop::{LoopHandle, PostAction};
use filedescriptor::Pipe;
use strum::IntoEnumIterator;
use wayland_client::{Connection, protocol::wl_data_offer::WlDataOffer};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1;

use crate::linux::platform::{PIPE_READ_TIMEOUT, read_fd_with_timeout};
use sumi::{ClipboardEntry, ClipboardItem, Image, ImageFormat, hash};

/// Text mime types that we'll offer to other programs.
pub(crate) const TEXT_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const FILE_LIST_MIME_TYPE: &str = "text/uri-list";

/// Text mime types that we'll accept from other programs.
pub(crate) const ALLOWED_TEXT_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

pub(crate) struct Clipboard {
    connection: Connection,
    loop_handle: LoopHandle<'static, ()>,
    self_mime: String,

    // Internal clipboard
    contents: Option<ClipboardItem>,
    primary_contents: Option<ClipboardItem>,
    // mirin: raw selections (a browser's copy, `write_raw_selection`): each MIME type offered and
    // its bytes, in place of `contents` while set.
    raw: Option<Vec<(String, Arc<[u8]>)>>,
    raw_primary: Option<Vec<(String, Arc<[u8]>)>>,

    // External clipboard
    cached_read: Option<ClipboardItem>,
    current_offer: Option<DataOffer<WlDataOffer>>,
    cached_primary_read: Option<ClipboardItem>,
    current_primary_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
}

pub(crate) trait ReceiveData {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>);
}

impl ReceiveData for WlDataOffer {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

impl ReceiveData for ZwpPrimarySelectionOfferV1 {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

#[derive(Clone, Debug)]
/// Wrapper for `WlDataOffer` and `ZwpPrimarySelectionOfferV1`, used to help track mime types.
pub(crate) struct DataOffer<T: ReceiveData> {
    pub inner: T,
    mime_types: Vec<String>,
}

impl<T: ReceiveData> DataOffer<T> {
    pub fn new(offer: T) -> Self {
        Self {
            inner: offer,
            mime_types: Vec::new(),
        }
    }

    pub fn add_mime_type(&mut self, mime_type: String) {
        self.mime_types.push(mime_type)
    }

    // mirin: pub(crate), for a drag's offer (`client.rs`).
    pub(crate) fn has_mime_type(&self, mime_type: &str) -> bool {
        self.mime_types.iter().any(|t| t == mime_type)
    }

    fn read_bytes(&self, connection: &Connection, mime_type: &str) -> Option<Vec<u8>> {
        let pipe = Pipe::new().unwrap();
        self.inner.receive_data(mime_type.to_string(), unsafe {
            BorrowedFd::borrow_raw(pipe.write.as_raw_fd())
        });
        let fd = pipe.read;
        drop(pipe.write);

        connection.flush().unwrap();

        match read_fd_with_timeout(fd, PIPE_READ_TIMEOUT) {
            Ok(bytes) => Some(bytes),
            Err(err) => {
                log::error!("error reading clipboard pipe: {err:?}");
                None
            }
        }
    }

    fn read_text(&self, connection: &Connection) -> Option<ClipboardItem> {
        let mime_type = self.mime_types.iter().find(|&mime_type| {
            ALLOWED_TEXT_MIME_TYPES
                .iter()
                .any(|&allowed| allowed == mime_type)
        })?;
        let bytes = self.read_bytes(connection, mime_type)?;
        let text_content = match String::from_utf8(bytes) {
            Ok(content) => content,
            Err(e) => {
                log::error!("Failed to convert clipboard content to UTF-8: {}", e);
                return None;
            }
        };

        // Normalize the text to unix line endings, otherwise
        // copying from eg: firefox inserts a lot of blank
        // lines, and that is super annoying.
        let result = text_content.replace("\r\n", "\n");
        Some(ClipboardItem::new_string(result))
    }

    fn read_image(&self, connection: &Connection) -> Option<ClipboardItem> {
        for format in ImageFormat::iter() {
            let mime_type = format.mime_type();
            if !self.has_mime_type(mime_type) {
                continue;
            }

            if let Some(bytes) = self.read_bytes(connection, mime_type) {
                let id = hash(&bytes);
                return Some(ClipboardItem {
                    entries: vec![ClipboardEntry::Image(Image { format, bytes, id })],
                });
            }
        }
        None
    }
}

// mirin: a raw selection as an item, for this app's own reads of it (`read`): its text, else
// its PNG.
fn raw_item(entries: &[(String, Arc<[u8]>)]) -> Option<ClipboardItem> {
    let find = |wanted: &str| {
        entries
            .iter()
            .find(|(mime, _)| mime == wanted)
            .map(|(_, bytes)| bytes)
    };
    if let Some(text) = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
        .into_iter()
        .find_map(find)
        .and_then(|bytes| String::from_utf8(bytes.to_vec()).ok())
    {
        return Some(ClipboardItem::new_string(text));
    }
    find(ImageFormat::Png.mime_type()).map(|bytes| ClipboardItem {
        entries: vec![ClipboardEntry::Image(Image {
            format: ImageFormat::Png,
            bytes: bytes.to_vec(),
            id: hash(bytes),
        })],
    })
}

impl Clipboard {
    pub fn new(connection: Connection, loop_handle: LoopHandle<'static, ()>) -> Self {
        Self {
            connection,
            loop_handle,
            self_mime: format!("pid/{}", std::process::id()),

            contents: None,
            primary_contents: None,
            raw: None,
            raw_primary: None,

            cached_read: None,
            current_offer: None,
            cached_primary_read: None,
            current_primary_offer: None,
        }
    }

    pub fn set(&mut self, item: ClipboardItem) {
        self.contents = Some(item);
        self.raw = None;
    }

    pub fn set_primary(&mut self, item: ClipboardItem) {
        self.primary_contents = Some(item);
        self.raw_primary = None;
    }

    // mirin: a raw selection this app offers, in place of an item.
    pub fn set_raw(&mut self, entries: Vec<(String, Arc<[u8]>)>) {
        self.contents = raw_item(&entries);
        self.raw = Some(entries);
    }

    pub fn set_raw_primary(&mut self, entries: Vec<(String, Arc<[u8]>)>) {
        self.primary_contents = raw_item(&entries);
        self.raw_primary = Some(entries);
    }

    // mirin: the types the current offer of the clipboard or the primary selection lists.
    pub fn offer_types(&self, primary: bool) -> Vec<String> {
        if primary {
            self.current_primary_offer
                .as_ref()
                .map(|offer| offer.mime_types.clone())
                .unwrap_or_default()
        } else {
            self.current_offer
                .as_ref()
                .map(|offer| offer.mime_types.clone())
                .unwrap_or_default()
        }
    }

    // mirin: whether the current offer is this app's raw selection (`set_raw`). The app's own
    // item (`set`) counts as another's: a producer's copy was replaced all the same.
    pub fn offer_is_ours(&self, primary: bool) -> bool {
        if primary {
            self.raw_primary.is_some()
                && self
                    .current_primary_offer
                    .as_ref()
                    .is_some_and(|offer| offer.has_mime_type(&self.self_mime))
        } else {
            self.raw.is_some()
                && self
                    .current_offer
                    .as_ref()
                    .is_some_and(|offer| offer.has_mime_type(&self.self_mime))
        }
    }

    // mirin: has the current offer's owner write `mime_type` into `fd`; `fd` closes here
    // either way (the compositor holds its own copy while the owner writes).
    pub fn receive(&self, primary: bool, mime_type: &str, fd: OwnedFd) {
        let asked = if primary {
            self.current_primary_offer.as_ref().is_some_and(|offer| {
                offer.has_mime_type(mime_type) && {
                    offer.inner.receive_data(mime_type.to_string(), fd.as_fd());
                    true
                }
            })
        } else {
            self.current_offer.as_ref().is_some_and(|offer| {
                offer.has_mime_type(mime_type) && {
                    offer.inner.receive_data(mime_type.to_string(), fd.as_fd());
                    true
                }
            })
        };
        if asked && let Err(error) = self.connection.flush() {
            log::error!("error asking for the selection: {error:?}");
        }
    }

    pub fn set_offer(&mut self, data_offer: Option<DataOffer<WlDataOffer>>) {
        self.cached_read = None;
        self.current_offer = data_offer;
    }

    pub fn set_primary_offer(&mut self, data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>) {
        self.cached_primary_read = None;
        self.current_primary_offer = data_offer;
    }

    pub fn self_mime(&self) -> String {
        self.self_mime.clone()
    }

    pub fn send(&self, mime_type: String, fd: OwnedFd) {
        // mirin: a raw selection writes the type asked for, or nothing.
        if let Some(raw) = &self.raw {
            if let Some((_, bytes)) = raw.iter().find(|(mime, _)| *mime == mime_type) {
                self.send_bytes(fd, bytes.to_vec());
            }
            return;
        }
        if let Some(text) = self.contents.as_ref().and_then(|contents| contents.text()) {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    pub fn send_primary(&self, mime_type: String, fd: OwnedFd) {
        if let Some(raw) = &self.raw_primary {
            if let Some((_, bytes)) = raw.iter().find(|(mime, _)| *mime == mime_type) {
                self.send_bytes(fd, bytes.to_vec());
            }
            return;
        }
        if let Some(text) = self
            .primary_contents
            .as_ref()
            .and_then(|contents| contents.text())
        {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    pub fn read(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_offer.as_ref()?;
        if let Some(cached) = self.cached_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_read = Some(item.clone());
        Some(item)
    }

    pub fn read_primary(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_primary_offer.as_ref()?;
        if let Some(cached) = self.cached_primary_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.primary_contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_primary_read = Some(item.clone());
        Some(item)
    }

    pub fn send_bytes(&self, fd: OwnedFd, bytes: Vec<u8>) {
        let mut written = 0;
        self.loop_handle
            .insert_source(
                calloop::generic::Generic::new(
                    File::from(fd),
                    calloop::Interest::WRITE,
                    calloop::Mode::Level,
                ),
                move |_, file, _| {
                    let file = unsafe { file.get_mut() };
                    loop {
                        match file.write(&bytes[written..]) {
                            Ok(n) if written + n == bytes.len() => {
                                written += n;
                                break Ok(PostAction::Remove);
                            }
                            Ok(n) => written += n,
                            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                                break Ok(PostAction::Continue);
                            }
                            Err(_) => break Ok(PostAction::Remove),
                        }
                    }
                },
            )
            .unwrap();
    }
}
