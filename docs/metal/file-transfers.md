# Native file transfers

Run `bun demo/file-transfers.tsx` from `packages/mirin-metal` with a debug
host built. The example starts with two demo source files. Drop a selection
on the light panel to replace them, then drag the dark panel into another
application. Escape cancels the drag. The demo displays filenames and
doesn't read, write or open the selected files.

| Desktop | Incoming file lists | Outgoing copies |
| --- | --- | --- |
| macOS | AppKit filenames | One AppKit dragging item per file URL |
| Windows | OLE file drops | Shell data object for the whole selection |
| Wayland | File URIs | File URIs and plain-text paths |
| X11 | Xdnd file URIs | Unavailable |

## Receiving a selection

Use `<View onDrop={handleFiles}>`. The deepest visible target receives
`enter`, then `over` as the pointer moves. Leaving or cancelling sends
`leave` with an empty list. A successful `drop` ends the sequence.
Coordinates are in logical window pixels. Only act on files at `drop`.
Treat the paths as untrusted input and check them before opening anything.

## Offering copies

Use `<View dragFiles={{ paths }} onDragEnd={({ dropped }) => …}>`. Hold
the left button and move at least six logical pixels. A click alone
doesn't start a session. The target chooses whether to accept a copy.
`dropped` reports the native result. It is false on cancellation, refusal
or an unavailable backend. No source file is removed. macOS uses a system
document preview and Windows uses the shell preview. Wayland accepts an
absolute PNG, JPEG or SVG path in `icon`. On macOS and Wayland, `iconSize`
defaults to 48 logical pixels and is clamped to 1–512.

Both directions require nonempty lists of absolute local UTF-8 paths
without control characters. Windows requires drive paths. A malformed list
disables the entire selection. The host only offers filesystem
paths supplied by the app. It doesn't create promised files, resolve
virtual items or guarantee that a recipient completed a copy.
