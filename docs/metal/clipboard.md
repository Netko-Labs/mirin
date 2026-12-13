# Formatted clipboard

Use [desktop services](desktop.md) on an open Metal window. A formatted
copy replaces the clipboard. A read returns `null` when the requested
representation is absent.

```ts
await main.desktop.writeHTML("<strong>Green tea</strong>", "Green tea");
const markup = await main.desktop.readHTML();
const fallback = await main.desktop.readText();

const png = await Bun.file("chart.png").bytes();
await main.desktop.writeImage(png);
const copy = await main.desktop.readImage();
```

`writeHTML(html, text)` publishes both formats together. The caller supplies
the plain text for apps without rich text support. The HTML must be nonempty.
Each string can contain up to 1 MiB of valid UTF-8 and cannot contain NUL.
`readHTML()` returns a string, which may include untrusted markup from
another app. Mirin never renders or sanitizes this string.

`writeImage(png)` accepts a `Uint8Array` containing a complete still PNG.
`readImage()` returns the encoded PNG bytes as a `Uint8Array`. Each image can
contain up to 8 MiB of encoded data and 16,777,216 pixels, with each side
at most 8192 pixels. The host checks the image stream row by row on a
background executor before publishing or returning its bytes. The API
does not transcode TIFF, DIB, JPEG or animated PNG.

## Platform behavior

| Platform | Native formats and limits |
| --- | --- |
| macOS | A single AppKit pasteboard item carries HTML and text, or PNG. |
| Windows | Requires a live host window. HTML uses the UTF-8 fragment offsets in `HTML Format` and the fallback uses `CF_UNICODETEXT`. Images use the registered `PNG` format. A busy clipboard can return `unavailable`. |
| X11 | The regular CLIPBOARD selection offers `text/html` and UTF-8 text targets, or `image/png`. The host accepts incremental reads. A write exceeding the server's maximum property request fails before replacing the selection. |
| Wayland | Formatted operations require a compositor with a supported data control protocol. Without one they return `unsupported`. The host offers the same content types as on X11 and an empty, opaque marker to confirm that the compositor accepted this copy. |

On Linux a source serves other apps while it owns the selection. The
clipboard may disappear when the host exits unless a desktop clipboard
manager retains it. Incoming transfers have a five-second deadline.

On Wayland, a window without keyboard focus may lack an ordinary clipboard
offer. When the compositor provides data control, `readText()` can retrieve
up to 1 MiB of plain text from the regular clipboard if the engine found
none. `writeText()` uses the same protocol for text up to 1 MiB. Larger
plain text copies and desktops without data control use the engine's
existing clipboard support, which can require a recent input event.
These operations leave the primary selection alone.

## Protocol and verification

The driver requires `desktop: 1` and `clipboardFormats: true`. The two
write operations send `writeHtml` with `html` and `text`, or `writeImage`
with `png` encoded as canonical padded base64. A successful write replies
with null. The read operations `readHtml` and `readImage` accept no other
parameters. Each returns a string or null. Invalid inputs fail before
publishing, and malformed or oversized native data produces `failed`.

Run `bun test packages/mirin-metal/test/desktop-clipboard.test.ts` at the
repository root. Run `cargo test --locked --lib desktop::clipboard::` in
`crates/mirin-metal`. The macOS test uses a unique pasteboard. The Linux
test requires an X display and uses its own test selection. Neither touches
the user's clipboard. The portable tests also check the Windows fragment
offsets and invalid data in both directions.
