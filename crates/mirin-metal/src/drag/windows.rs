//! Let the Windows shell build an IDataObject for the entire selection
//! and run its normal copy-only OLE drag loop (including Escape).

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sumi::{Context, FileDragEnded, Window};
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::{Com::IDataObject, Ole::DROPEFFECT_COPY};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, VK_LBUTTON};
use windows::Win32::UI::Shell::{
    BHID_DataObject, Common::ITEMIDLIST, ILCreateFromPathW, ILFree,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
};

use super::RootView;

pub(super) fn start(
    window: &Window,
    paths: Vec<String>,
    ended: FileDragEnded,
    cx: &Context<RootView>,
) {
    // SHDoDragDrop pumps messages synchronously. Leave the input handler
    // and release sumi's window/app borrows before the shell can reenter.
    cx.spawn_in(window, async move |_, cx| {
        let hwnd = cx.update(|window, _| handle(window)).ok().flatten();
        ended(hwnd.and_then(|hwnd| drag(hwnd, &paths)).unwrap_or(false));
    })
    .detach();
}

fn handle(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return None;
    };
    Some(HWND(raw.hwnd.get() as *mut _))
}

struct Item(*mut ITEMIDLIST);

impl Item {
    fn from_path(path: &str) -> Option<Self> {
        // SAFETY: The path was validated as an absolute local drive path.
        // HSTRING owns a NUL-terminated UTF-16 buffer for this call.
        let id = unsafe { ILCreateFromPathW(&HSTRING::from(path)) };
        (!id.is_null()).then(|| Self(id))
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: This is the unique owner of a non-null shell allocation.
        unsafe { ILFree(Some(self.0)) };
    }
}

fn pressed(hwnd: HWND) -> bool {
    // SAFETY: Both queries are read-only. sumi captures the pointer on
    // mouse-down, so a synthetic move alone cannot initiate an OLE drag.
    unsafe { GetCapture() == hwnd && GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 }
}

fn drag(hwnd: HWND, paths: &[String]) -> Option<bool> {
    if !pressed(hwnd) || u32::try_from(paths.len()).is_err() {
        return None;
    }
    let items: Vec<Item> = paths
        .iter()
        .map(|path| Item::from_path(path))
        .collect::<Option<_>>()?;
    let ids: Vec<_> = items.iter().map(|item| item.0.cast_const()).collect();
    // SAFETY: The UI thread has initialized OLE in sumi. The array holds
    // live fully qualified IDs, with all owners in scope through the drag.
    let selection = unsafe { SHCreateShellItemArrayFromIDLists(&ids) }.ok()?;
    // SAFETY: BHID_DataObject returns an IDataObject, owned by this scope.
    let data: IDataObject = unsafe { selection.BindToHandler(None, &BHID_DataObject) }.ok()?;
    if !pressed(hwnd) {
        return None;
    }
    // SAFETY: This thread owns the window with mouse capture. The shell
    // supplies the default IDropSource and borrows data for the entire loop.
    let effect = unsafe { SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY) }.ok()?;
    Some(effect == DROPEFFECT_COPY)
}
