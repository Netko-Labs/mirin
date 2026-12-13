//! CF_HTML plus CF_UNICODETEXT, or the registered PNG format.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{AsyncApp, WindowHandle};
use windows::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{
                GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
            },
        },
    },
};

use super::{cf_html, DesktopError, Format, Transfer};
use crate::window::RootView;

const CF_UNICODETEXT: u32 = 13;

struct Clipboard;

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: Created only after a successful OpenClipboard on this thread.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

// Win32 takes ownership only on a successful SetClipboardData.
struct Block(HGLOBAL);

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: This movable allocation is unlocked and still ours.
        unsafe {
            let _ = GlobalFree(Some(self.0));
        }
    }
}

impl Block {
    fn new(bytes: &[u8]) -> Result<Self, DesktopError> {
        // SAFETY: Allocate enough for this representation and clear any
        // allocator padding so another application cannot read stale bytes.
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()) }
            .map_err(|_| DesktopError::Failed)?;
        let block = Self(handle);
        // SAFETY: We exclusively own the fresh allocation until it is handed
        // to Windows. The source cannot overlap it and the lock spans the copy.
        unsafe {
            let address = GlobalLock(handle).cast::<u8>();
            if address.is_null() {
                return Err(DesktopError::Failed);
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), address, bytes.len());
            let _ = GlobalUnlock(handle);
        }
        Ok(block)
    }

    fn publish(self, format: u32, _clipboard: &Clipboard) -> Result<(), DesktopError> {
        // SAFETY: Our clipboard is open and self owns an unlocked movable block.
        unsafe { SetClipboardData(format, Some(HANDLE(self.0 .0))) }
            .map_err(|_| DesktopError::Failed)?;
        std::mem::forget(self);
        Ok(())
    }
}

fn register(format: Format) -> Result<u32, DesktopError> {
    let name = match format {
        Format::Html => w!("HTML Format"),
        Format::Png => w!("PNG"),
    };
    // SAFETY: A static, NUL-terminated UTF-16 format name.
    let id = unsafe { RegisterClipboardFormatW(name) };
    (id != 0).then_some(id).ok_or(DesktopError::Unavailable)
}

fn read(format: Format, _clipboard: &Clipboard) -> Result<Option<Vec<u8>>, DesktopError> {
    let id = register(format)?;
    // SAFETY: We hold the clipboard open. Both registered formats store their
    // bytes in a global memory object that remains owned by the system.
    let mut bytes = unsafe {
        if IsClipboardFormatAvailable(id).is_err() {
            return Ok(None);
        }
        let data = GetClipboardData(id).map_err(|_| DesktopError::Failed)?;
        let handle = HGLOBAL(data.0);
        let len = GlobalSize(handle);
        if len == 0 || len > format.limit() + cf_html::EXTRA {
            return Err(DesktopError::Failed);
        }
        let ptr = GlobalLock(handle).cast::<u8>();
        if ptr.is_null() {
            return Err(DesktopError::Failed);
        }
        let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
        let _ = GlobalUnlock(handle);
        bytes
    };
    match format {
        Format::Html => cf_html::decode(&bytes)
            .map(Some)
            .ok_or(DesktopError::Failed),
        Format::Png => {
            // GlobalSize includes padding. The PNG IEND checksum ends in 0x82.
            while bytes.last() == Some(&0) {
                bytes.pop();
            }
            Ok(Some(bytes))
        }
    }
}

pub(super) fn run(
    transfer: Transfer,
    window: Option<WindowHandle<RootView>>,
    cx: &mut AsyncApp,
) -> Result<Option<Vec<u8>>, DesktopError> {
    let hwnd = window
        .ok_or(DesktopError::Unavailable)?
        .update(cx, |_, window, _| {
            match HasWindowHandle::window_handle(window).ok()?.as_raw() {
                RawWindowHandle::Win32(raw) => Some(HWND(raw.hwnd.get() as *mut _)),
                _ => None,
            }
        })
        .map_err(|_| DesktopError::Unavailable)?
        .ok_or(DesktopError::Unavailable)?;
    // SAFETY: The host owns the live HWND on this thread. No reentrant
    // foreground work or await separates opening and closing the clipboard.
    unsafe { OpenClipboard(Some(hwnd)) }.map_err(|_| DesktopError::Unavailable)?;
    let clipboard = Clipboard;
    let (id, content, fallback) = match transfer {
        Transfer::Read(format) => return read(format, &clipboard),
        Transfer::WriteHtml { html, text } => {
            let text: Vec<_> = text
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            (
                register(Format::Html)?,
                Block::new(&cf_html::encode(&html))?,
                Some(Block::new(&text)?),
            )
        }
        Transfer::WriteImage(bytes) => (register(Format::Png)?, Block::new(&bytes)?, None),
    };
    // SAFETY: This thread holds the open clipboard and has prepared every representation.
    unsafe { EmptyClipboard() }.map_err(|_| DesktopError::Failed)?;
    content.publish(id, &clipboard)?;
    if let Some(text) = fallback {
        text.publish(CF_UNICODETEXT, &clipboard)?;
    }
    Ok(None)
}
