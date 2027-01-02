# Mirin Metal

Mirin Metal renders React components as native GPU UI. Bun runs the app and
React reconciler. The Rust host draws the result with sumi, Mirin's fork of
Zed's GPUI. A driver and host exchange newline-delimited JSON over stdio.

This document records the element tree, patch protocol, platform findings
and benchmarks. See [Architecture](architecture.md) for the running system
and [API design](api-design.md) for the public contracts. Public API changes
require owner sign-off.

**Alpha status.** The Rust crate builds standalone in `crates/mirin-metal`
with its own manifest and lockfile. Linux (Wayland, X11 fallback) is the
primary platform. CI also builds and tests on macOS. Windows is unverified.
Metal grew from the `mirin-native` spike imported on 2026-10-29.

**The engine (2026-11-15).** Metal draws with sumi (`forks/sumi`, with
`forks/taffy-next`), its own engine: Zed's GPUI, forked at Zed `703b5ac3`,
renamed and cut to what Metal calls
([`docs/metal/engine.md`](metal/engine.md)). Until 2026-11-14 it built on
forks of the crates.io release gpui 0.2.2 (`forks/gpui`, `forks/taffy`,
`forks/blade-graphics`), which are gone from the tree. This document's
findings were written as the work happened: where one says GPUI, the GPUI
fork, `forks/zed` or `gpui_linux`, read sumi (`forks/sumi`, `sumi-linux`);
where one names those three older paths, the code is in git history and
what was carried over is in `forks/sumi/MIRIN.md` and
`forks/taffy-next/MIRIN.md`
([`docs/metal/gpui-next.md`](metal/gpui-next.md) has the move).

## 0. Building a Metal app

- Use `@mirinjs/metal` for React primitives, rendering, the native host
  transport and the `mirin-metal run` launcher. The public entry point is
  `packages/metal/src/index.ts`.
- Use `@mirinjs/metal-ui` for unstyled controls and behaviors. Its package
  exports also include hooks, the primitive kernel, Tailwind and icons.
- Start with the [setup guide](getting-started.md) or run the counter demo
  in section 6. Section 3 distinguishes the current host from the proposed
  in-process runtime.

## Read-only fields

The host advertises `"readOnly":true` on the protocol event. When a
`TextInput` has `readOnly` set, the driver sends the controlled value and
the flag. The native field keeps focus, selection, navigation and copy
for ordinary text. Tab moves focus even in a multiline field configured
to insert tabs. A non-editing submit action still works. Keyboard edits,
cut, paste, IME edits, simulated replacements and accessibility edits are
blocked. Locking a field discards pending composition. The driver can
still change its value or unlock it.

The host also reports the read-only state to assistive technology.
Setting accessibility metadata alone never changes editing behavior.
Without the capability, the driver renders static text without focus or
selection and masks secure text. Metal UI uses this behavior for locked
inputs and textareas and for the text field of a disabled combobox.

## Desktop request protocol

The host announces `"desktop":1` on its existing protocol event. The
[desktop driver](../packages/metal/src/lib/desktop-channel.ts) keeps
a per-host queue until negotiation. It sends no desktop requests to an
older host. A silent host releases the queue after five seconds. Requests
can complete in any order. Closing the channel rejects pending requests.
The renderer's existing first-tree and patch handshake is independent.

```json
{"desktop":{"id":1,"op":"openDialog","directory":false,"multiple":false}}
{"type":"desktop","id":1,"result":["/tmp/notes.txt"]}
{"desktop":{"id":2,"op":"focus"}}
{"type":"desktop","id":2,"error":"unavailable"}
```

IDs are positive safe integers. A response carries exactly one result
or error. Acknowledgements and cancelled pickers return null. The host
reports `invalid`, `unsupported`, `unavailable` or `failed`. The driver adds
`protocol` and `timeout`. It waits 30 seconds for most operations and
15 minutes for pickers, interactive screenshots and shortcut registration.
The host can independently send `{"type":"tray","action":"activate"}`
or `{"type":"globalShortcut","id":"open"}` for active subscriptions.

Additional operations require a true flag alongside desktop version 1.
Hosts can still return `unsupported` when a system service is absent.

- `clipboardFormats` enables `readHtml`, `writeHtml`, `readImage` and
  `writeImage`. HTML writes include a plain-text fallback. The wire carries
  [PNG bytes](metal/clipboard.md) in canonical base64.
- `desktopActions` enables `confirm`, `idleSeconds`, `setBadge`,
  `notifyAction` and the optional `menu` field of a tray entry.
  A click on a notification sends `{"type":"notification","id":4}` with
  the original request ID. Tray Show sends `activate` and Quit sends
  `{"type":"tray","action":"quit"}`. The app decides how to respond.
- `windowSharing` enables the [system picker](metal/sharing.md).
  `shareWindow` returns null on cancellation or the decimal request ID as
  a string. `shareFrame` and `stopSharing` take that numeric ID as `session`.
- `hostVersion` is optional metadata for [local diagnostics](metal/diagnostics.md).
  The timeline associates interactions with a subsequent frame by observation.

Native menu support requires both `"desktop":1` and `"applicationMenu":true`
in the announcement. A `setApplicationMenu` command contains `menus`,
an array of labeled groups of command or separator items. Commands carry
an ID, label, shortcut (empty when absent), checked and disabled flags.
The host rejects the entire replacement if validation fails. A click
produces `{"type":"applicationMenu","revision":4,"id":"save"}`, where
the revision is the request ID of the installation. The driver discards
stale revisions and unknown or disabled IDs.

`"popupMenu":true` with `"desktop":1` enables menus at a point of the window
on macOS. The driver numbers each menu. `popupMenu` is answered when that menu
closes, with the chosen ID or null. `updatePopupMenu` and `closePopupMenu`
name the same number, and do nothing once it has closed.

```json
{"desktop":{"id":6,"op":"popupMenu","menu":1,"at":{"x":40,"y":90},"items":[{"type":"command","id":"open","label":"Open","shortcut":"Cmd+O","checked":false,"disabled":false}]}}
{"desktop":{"id":7,"op":"closePopupMenu","menu":1}}
{"type":"desktop","id":7,"result":null}
{"type":"desktop","id":6,"result":null}
```

`"windowPlacement":true` with `"desktop":1` enables `windowBounds`,
`setWindowBounds` and `setAlwaysOnTop`. A frame uses named fields and
logical pixels relative to its display. Display IDs can be zero. Requests
to an older host fail locally with `unsupported`. These are desktop
requests, separate from the existing content-size command.

```json
{"desktop":{"id":3,"op":"windowBounds"}}
{"type":"desktop","id":3,"result":{"displayId":0,"x":50,"y":60,"width":700,"height":440}}
{"desktop":{"id":4,"op":"setWindowBounds","bounds":{"displayId":0,"x":80,"y":90,"width":700,"height":440}}}
{"desktop":{"id":5,"op":"setAlwaysOnTop","enabled":true}}
```

`"desktopEvents":true` with `"desktop":1` enables host-wide notifications
without a request ID or node ID. The display ID in
`{"type":"displayChange","id":0,"kind":"removed"}` identifies the affected
display. The other kinds are `added` and `changed`. The driver can request
an updated snapshot with `displays`. Power events use only the type field,
`{"type":"systemSleep"}` or `{"type":"systemWake"}`.

See the [operation schemas](../crates/mirin-metal/src/desktop/wire.rs)
and [desktop services guide](metal/desktop.md) for inputs, return values,
OS requirements and the standalone build flow. Simulated and accessibility
field edits also work before the first patch creates the document index
and immediately after a full tree replacement.

## 0b. Direction: a desktop environment

Metal is the app platform of a new Linux desktop environment the owner is
building: it powers the DE's native apps, and the DE also needs a shell
(panels, launcher, notifications, and similar system surfaces). Design for
that, not for a single demo app:

- **Many resident apps.** Per-app CPU and memory multiply across the desktop.
  Prefer retained trees with patch updates over whole-tree rebuilds, in-process
  FFI over the stdio host, production React builds, and idle processes that do
  no work.
- **Shell surfaces.** Window creation should grow past "one top-level window":
  multiple surfaces per process and Wayland layer-shell surfaces (anchored,
  exclusive-zone panels and overlays) for the shell. Layer surfaces exist in the
  GPUI fork and the alpha host (`MIRIN_METAL_SURFACE`, section 6), and so do
  session-lock surfaces (`{ role: "lock" }`, unlocked only by `unlock()`);
  choose a named output with `output` and start one host per screen.
  Native popup surfaces and automatic per-output creation remain proposals.
  A desktop surface is drawn at the rate it is patched whether or not it has
  the keyboard: the engine holds a window that is not the active one to 30
  frames a second (`WindowOptions::inactive_frame_interval`), and a layer
  surface that takes no keyboard is never active, so the host lifts that
  limit for layer and lock surfaces (`surface.rs`, `with_role`). An app's
  window in the background keeps it. `bench/inactive-rate.tsx` shows it.
- **System-wide concerns.** Theming, fonts, input methods, and accessibility
  should come from the session, not each app. Inter-app IPC and the shell's
  APIs belong in a shared surface, not app-private code.
- **Owning the stack.** Forking GPUI is acceptable when it unblocks
  performance or platform needs; keep the fork's changes small and documented.

## 1. Shape

```txt
normal React ──react-reconciler──▶ element tree JSON ──▶ mirin-metal (sumi) ──▶ GPU pixels
     ▲                                                          │
     └──────────────── interaction events (node id) ────────────┘
```

| Piece | Lives in | Role |
| --- | --- | --- |
| `@mirinjs/metal` | `packages/metal` | Custom React renderer. Host components `<View>` and `<Text>`; the first commit sends the host tree as JSON over a transport, and each later one only what it changed (a patch, section "Patches") to a host that takes them; events come back keyed by node id and invoke the matching handler. |
| `mirin-metal` crate | `crates/mirin-metal` | Parses trees and patches strictly (`tree.rs`, `patch/`; unknown fields, ops and ids rejected), keeps the tree and patches it in place (`patch::Document`), maps it to sumi elements (`render.rs`), owns the window and event loop (`window.rs`, `drive.rs`), and reports interactions (`events.rs`). |
| `mirin-metal-host` | `crates/mirin-metal/src/bin/host.rs` | Alpha transport: a subprocess speaking newline-delimited JSON. Trees and patches in on stdin, events out on stdout. |

The model deliberately mirrors React Native: the driver (React in Bun) owns
state and describes UI; the renderer is a pure function of the latest tree.
A whole tree replaces the last one ("last write wins" per update tick);
patches change it in place, in order (section "Patches").

## 2. Element tree (v2)

```json
{
  "type": "view",
  "props": {"id": "1", "fill": true, "direction": "row", "background": "#111114"},
  "children": [
    {"type": "view", "props": {"id": "2", "width": 220, "scroll": true, "padding": 12}, "children": [
      {"type": "text", "props": {"size": 11, "weight": "semibold", "color": "#8b8b96"}, "children": ["CONNECTIONS"]},
      {"type": "view", "props": {"id": "3", "onPress": true, "hoverBackground": "#1f1f27"}, "children": [
        {"type": "text", "props": {"truncate": true}, "children": ["Check SQLite"]}]}]},
    {"type": "input", "props": {"id": "4", "value": "select 1", "multiline": true, "mono": true,
      "autofocus": true, "onChange": true, "onSubmit": true}}
  ]
}
```

- `view`: `direction`, `gap`, `padding` / `paddingX` / `paddingY`, `width`,
  `height`, `minWidth`, `minHeight`, `maxHeight`, `flex` (grow from a zero
  basis, CSS `flex: N 1 0%` / React Native `flex`), `grow` (grow from the
  content size, CSS `flex-grow`), `shrink`, `fill`, `center`, `align` (`start|center|end|stretch`), `justify`
  (`start|center|end|between`), `background`, `hoverBackground`, `cornerRadius`,
  `borderWidth` (1 or 2), `borderColor`, `scroll` (vertical), `scrollX`, `clip`, `opacity`,
  `onPress`, `onScroll` and `scrollThrottle` (a scroll view's offset, "Scroll views" below),
  `pressedBackground`, `hoverBorderColor`, `pressedBorderColor` (looks the
  host draws for a state, below), `onFocusChange` (section "Focus"),
  `onAccessAction` and `nativeId` (section 4, "Accessibility"),
  `pulse` (`{"from","to","periodMs","fps"}`: the view's opacity in a loop,
  below), `transitionMs` (offsets and opacity eased to new ones, "Motion"
  below), `material` (`thin|regular|thick|paper|veil`: glass the compositor
  draws, "Glass (Dashi)" and "Glass (macOS)" in §4), `cursor`
  (`col-resize|row-resize`: the arrows a divider shows under the pointer).
  `id` is required for `onPress`, `hoverBackground`, `cursor`, and `scroll`
  (GPUI keeps per-element state for those); the TypeScript side sends one for
  every node.
- Looks for a state (`src/render/looks.rs`), drawn by the host with no round
  trip through the driver: `hoverBackground` and `hoverBorderColor` while
  the pointer is over the view, `pressedBackground` and
  `pressedBorderColor` while the left button is held down on it (GPUI's
  active style; the pressed border wins over the hovered one), and a text's
  `hoverColor` while the nearest view around it with an `id` is hovered
  (GPUI's group hover; the text needs its own `id` too, which a patching
  driver gives every node). Each needs the view's `id`. A press shows its
  look whether or not it presses anything, and in a retained subtree too:
  sumi's active style ignores `prevent_default` (which only stops a press
  moving the focus, and the host prevents it for every press, `pointer.rs`)
  and notifies the view it is drawn in on a press and a release, as a hover
  does, so the subtree is drawn again (`render::looks_tests`, retained and
  not). A host that draws them says `"stateLooks":true` in its `protocol`
  line (names `MIRIN_METAL_STATE_LOOKS`); one from before refuses a tree
  with any of them. `@mirinjs/metal`: `pressedBackgroundColor`,
  `hoverBorderColor`, `pressedBorderColor` on a view's style and
  `hoverColor` on a text's (and a view's `textStyle`).
- `pulse` (`src/pulse.rs`): the view's opacity goes from `to` (1) down to
  `from` (0.4) and back over `periodMs` (2000, at least 400) as a cosine,
  multiplying `opacity`: a tag that breathes. It is worked out from the
  clock as the window renders, held for a whole step (`fps`, 4 a second,
  1 to 10), and the window asks to render again at the next step with one
  timer for all its pulses, never with `request_animation_frame`: a
  breathing tag costs 2 to 10 frames a second, not the display's rate, and
  nothing is drawn between steps. Every pulse keeps time from the host's
  start, so two with one period breathe together. A pulsing view is never
  part of a retained subtree (`retain.rs` `pure_view`: its drawing changes
  with no new content). Reduce Motion stands every pulse still at `to` and
  asks for no frame: a `{"reduceMotion":true}` stdin line (`false` to turn
  it off; `setReduceMotion()` on the transport), or
  `MIRIN_METAL_REDUCE_MOTION=1` as the host starts (`reduceMotion` in
  `spawnNativeHost`'s options); it is the host's, kept across a resident
  host's hide and open. Under a check (`MIRIN_METAL_CHECK=1`) pulses stand
  still too, so its frames settle. A host that does this says
  `"pulse":true` in its `protocol` line (names `MIRIN_METAL_PULSE`); one
  from before refuses a tree with `pulse` and the line.
- The caret blinks (`src/caret/blink.rs`): its opacity follows a 1,250 ms
  cycle, shown until 40%, eased out (`cubic-bezier(.6, 0, .4, 1)`) to
  nothing by 60%, hidden until 80% and eased back in by its end (Phase). It
  only fades: its width, height and colour never change, and its place is
  never animated (it moves with each letter in the frame the letter
  appears; a click, the arrows, Home and End jump). It stays solid while
  keys come in and while the caret or the text changes (typing, deleting,
  a click, a paste, undo, the driver's value), and blinks again 500 ms
  after the last, from the shown start; a field taking the keyboard or the
  window becoming active restarts it so. After about 10 s with nothing new
  it stops, shown, at the end of the cycle it is in (10.5 s), and asks for
  nothing more: no frame, no timer, until the next key or change (battery,
  and WCAG 2.2.2). Sumi presents the fade at display cadence (40% of
  each cycle). During a fade it updates the alpha of a single quad in
  the existing scene. The view wakes on a timer for the next phase.
  The shown and hidden holds each need one draw. The whole surface is
  still presented. The [dashboard measurements](metal/store.html#caret)
  count view renders and process CPU, independent of display frames.
  The caret disappears in an inactive window, in a field without focus
  or when text is selected. It returns at the start of the cycle. While an
  input method composes the caret is steady until the text is committed.
  Under Reduce Motion (the `reduceMotion` line above) it blinks twice as
  a hard on and off at the same rhythm (off at each fade's middle),
  with no display frames, then stays. The host's blink is on unless the driver says otherwise: a
  `{"caretBlink":false}` stdin line (`true` to turn it on again;
  `setCaretBlink()` on the transport), or `MIRIN_METAL_CARET_BLINK=0` as
  the host starts (`caretBlink: false` in `spawnNativeHost`'s options); it
  is the host's, kept across a resident host's hide and open. Off, and
  under a check, every caret is steady. A host that does this says
  `"caretBlink":true` in its `protocol` line (names
  `MIRIN_METAL_CARET_BLINK`); one from before refuses the line.
- Presses go to the innermost view that handles them, and stop there: a left
  click fires `press` on the deepest `onPress` view under the pointer only,
  a right click fires `contextmenu` on the deepest `onContextMenu` view only,
  and a press starts a capture (`pointer`) on the deepest `onPointer` view
  only. Every phase of a capture (`down`, each `move`, `up`) says the
  modifiers held, in the names a press uses (`shift`, `ctrl`, `alt`, `meta`;
  `PointerInfo.modifiers`), and a modifier pressed or let go while the button
  is down sends a `move` where the pointer is, so a drag's rule can change
  without the pointer moving (since 2026-11-14; a host older than that says
  none, and `modifiers` is then absent). Ancestors with the same handler stay quiet, as on the web when every
  handled press calls `stopPropagation`, and so does a view another is drawn
  over (an event block over a calendar's time slot). A press, a menu, and a
  capture are claimed separately (a slider inside a pressable card drags,
  and a click on the card around it presses). Hover is not claimed: every
  view under the pointer is hovered (`hover`, `hoverBackground`), as in CSS.
  Until 2026-11-05 every view under the pointer with the handler fired (a
  checkbox inside a pressable row toggled and pressed the row); code that
  relied on that must call the outer action from the inner handler. The
  renderer decides in `src/press.rs`: GPUI runs listeners in reverse paint
  order, so the first view to claim a press is the innermost, topmost one,
  and the claims reset in each press's capture phase.
- Menus that behave as a desktop's (since 2026-12-17), two opt-in props:
  - `pressOnRelease` on an `onPress` view: a button let go over it (the left
    or the right) presses it though the press began elsewhere, once the
    pointer is `RELEASE_TRAVEL` (6 px) or more from where the button went
    down. Hold the right button on a page, move onto a row of the menu it
    opened, let go: the row is chosen; a plain click that opens a menu under
    the pointer never chooses the row it lands on, nor does a release where
    the press began. The innermost such view under the pointer takes the
    release; a left press that began on the view is its own click, as
    without the prop, so it is pressed once.
  - `passRightPress` on an `onContextMenu` view (an overlay's outside, with
    `occlude`): after its `contextmenu`, the right press goes on to
    whatever is under it, an embed included, once the view has left the
    tree. The app closes the overlay in its handler (answering what it must
    first: a browser's page menu is answered before the press reaches the
    page); the host keeps the press, and the release if it comes meanwhile,
    until a tree without the view comes, draws that tree at once (not when
    the compositor next asks for a frame, which a window out of sight may
    not do for a while), and sends them again where they were made
    (`PassedPress::replay`), so they find what is under them now. One right press closes
    a menu and opens the next one where it was made, over a page or the
    app's own views. A newer press drops a waiting one, and so does the
    view staying `PASS_WAIT` (750 ms).
    An overlay on a surface of its own (a layer over another of the app's
    surfaces) can't reach the one under it this way: the app passes the
    right click on itself, with `simulate({kind: "contextmenu", x, y})` on
    the host under it, a real right press and release at that point (in
    its window pixels) that the innermost `onContextMenu` view there takes.
  A host that takes them says `"pressOnRelease":true` and
  `"passRightPress":true` in its `protocol` line; an older one refuses a
  tree with either, so a driver sends each only to a host that said so
  (`src/press.rs`, `press/gpui_tests.rs`; `packages/metal`
  `test/menu-presses.test.ts`).
- `cursor`: a host that shows it says `"cursor":true` in its `protocol` line.
  An older one refuses a tree with it, so `@mirinjs/metal` sends
  `style.cursor` only to a host that said so. It wins over the pointing hand
  an `onPress` view gets, and the view needs its `id`.
- `text`: string children plus `color`, `size`, `weight`
  (`thin|extralight|light|normal|medium|semibold|bold|extrabold|black`, CSS's
  100 to 900), `mono` (the family
  `MIRIN_METAL_MONO_FONT` names, `spawnNativeHost({ monoFont })`, when the
  app registered it or fontconfig has it, else fontconfig's `monospace`; on
  macOS and Windows the named family at its word, else Menlo or Consolas:
  `fonts::pick_mono`. Until 2026-12-17 macOS was asked for a family called
  "monospace", which it lacks, and drew bold and italic code plain),
  `display` (the
  display cut of the words' own family, its name and " Display" when
  fontconfig has that family: Inter's is Inter Display; else the words'
  family. `MIRIN_METAL_DISPLAY_FONT` overrides it when the app registered
  the family it names or fontconfig has it; `mono` wins. An app bundles
  fonts by listing their files in `MIRIN_METAL_FONT_FILES` (absolute paths,
  separated as `PATH` is; `spawnNativeHost({ fonts, displayFont })`): the
  host registers them with the text system as it starts, before the first
  window, and passes over, on stderr, a file that is missing or not a font
  (`src/app_fonts.rs`). A host from before it ignores both, and display text
  keeps the words' cut. Until 2026-12-02 it was Inter Display
  whenever installed, so words in Noto Sans got Inter Display numbers
  beside them), `tabular` (figures of one width, OpenType `tnum`: a number
  that changes keeps its place and a column of numbers lines up; a host
  that takes it says `"tabularFigures":true`, names
  `MIRIN_METAL_TABULAR_FIGURES`, and `@mirinjs/metal` sends it for
  `fontVariant: ["tabular-nums"]`, as React Native names it), `truncate`,
  `opacity`, `hoverColor` (above, "Looks for a
  state") and `nativeId` (section 4, "Accessibility"). Words are set in the family
  `MIRIN_METAL_FONT` names (`spawnNativeHost({ font })`) when the app
  registered it (`fonts`) or fontconfig has it (Dashi's session names
  Inter), else fontconfig's `sans-serif`; a family fontconfig lacks is
  passed over, said on stderr, since the text system would draw it in a
  fallback face without weights (`src/fonts.rs`). On macOS, `font: ".SystemUIFont"`
  selects the native UI family directly, even when a separate fontconfig
  installation supplies a different default. The text system finds the face nearest the
  weight and draws a variable face at any weight on its axis (sumi's
  `cosmic_text_system.rs`); until 2026-11-17 the protocol took only `normal`
  to `bold`, so Inter Light or Thin was never asked for and a light number
  came out Regular (`src/fonts.rs`). A host that takes all nine says
  `"fontWeights":true` in its `protocol` line and one that takes `display`
  says `"displayFont":true` (names `MIRIN_METAL_FONT_WEIGHTS`,
  `MIRIN_METAL_DISPLAY_FONT`); one from before refuses a tree with either, so
  a driver sends them only to a host that said so. `@mirinjs/metal` takes
  `fontWeight` as `"100"`–`"900"` or the names, and `fontFamily: "display"`.
- `dots`: a row or field of dots drawn in one paint, no element per dot
  (`src/dots.rs`): `count` across, `rows` down (1), centres `pitch` apart,
  each `radius` round; the first `lit` (row by row) in `color` (white), the
  rest in `unlitColor` (not drawn without it); `head`, one dot in
  `headColor` (`color`), a ring with `headRing`; `cells`, one character a
  dot (`0` unlit, `1` lit, `2` a ring in `color`), wins over `lit`;
  `opacity`, `id`. Its box is `(count - 1) × pitch + 2 × radius` by the same
  of its rows; at most 4096 dots are drawn (`MAX_DOTS`), the box shrinking
  to them. A canvas paints a quad per dot (a ring is a quad with a border
  of a third of the radius, 1–2 px), so a 60-dot timer row is one node
  whose lit count changing is one prop and one paint; as views it was 60
  elements built and laid out each frame, and as an SVG mask it was parsed
  and rasterised again on every change (Dashi's Inks, 2026-11-17). A host
  that draws it says `"dots":true` in its `protocol` line (names
  `MIRIN_METAL_DOTS`); one from before refuses a tree with it.
  `@mirinjs/metal`: `<Dots count pitch radius lit color unlitColor head
  headColor headRing cells opacity />`.
- `textgrid`: text in fixed cells drawn in one paint, no element per span
  (`src/text_grid.rs`): a terminal's screen, a hex dump. `columns`,
  `cellWidth` and `cellHeight` (px; a fraction is kept, and cells still meet
  on whole device pixels), `size` (16), `color` (white), `opacity`, and
  `lines`: the rows from the top, each a list of spans. A span has `x` (its
  first column), `width` (in columns), `text`, `color`, `background`,
  `bold`, `italic`, `underline` (`single`, `double`, `curly`, `dotted` or
  `dashed`), `underlineColor`, `lineThrough` and `opacity` (not its
  background's). The node is `columns` by `lines` cells whatever the spans
  say. A span with one scalar per column puts each in its own column,
  independent of the font's advance. One grapheme occupying two cells
  stays together even when made of two scalars, such as a flag. Other
  spans with unequal scalar and cell counts are centred as one cluster.
  Box-drawing and block characters (U+2500 to U+259F) are shapes that fill
  their cells, not glyphs: lines join from row to row at any cell height. Text is
  in the `mono` family. A screen reader hears a grid as one text, a line a
  row. A patch sets a whole node, and a view holding a grid is a retained
  subtree. A separate grid per row lets a single edit send and rebuild
  one row. Grouping rows that change together saves work on a full redraw.
  The Rust reader decodes compact numeric-ID grid sets directly into
  `TextGridProps`, avoiding two tagged enums per grid. It reads
  [escaped text and styles](metal/engine.md#quotes-links-and-dimmed-output)
  without restarting the row. The
  [other operations in the same patch](metal/engine.md#redrawing-a-grid-and-moving-the-cursor),
  cursor updates included, are read as section 5b says. An unsupported
  envelope or a failed decode sends the entire patch through the general
  parser.
  Wire format, operation order, rollback and resync stay the same.
  A 172 × 43 screen
  of four-character spans, all of it new 60 times a second, took 4.2 ms a
  frame and 32% of a core against 10 ms and 70% as a view and a text a span;
  one row of it, 1.3 ms (M-series Mac, 2×, 2026-12-17). A host that draws it
  says `"textGrid":true` in its `protocol` line (names
  `MIRIN_METAL_TEXT_GRID`); one from before refuses a tree with it.
  `@mirinjs/metal`: `<TextGrid columns cellWidth cellHeight fontSize color
  lines opacity />`, its spans with `backgroundColor`. See the
  [Latty replay](metal/latty.html#measure),
  [120 Hz results](metal/latty-120.html),
  [latency from the PTY to the compositor](metal/latty-latency.md) and
  [Sumi cache limits](metal/engine.md#terminal-rendering-2026-12-18).
  The host now walks glyph positions once for successive wide characters.
  On macOS, a system Menlo row can reuse its shaped layout as letters and
  digits change. The host paints the current glyph IDs, styles and colours.
  [Window presentation](metal/engine.md#presenting-a-changed-window-on-macos)
  is measured separately from CPU frame construction.
- `embed`: what another process draws, such as a web page: `id`
  (required; the connection is kept by it), `socket`, `width`, `height`,
  `fill`, `cornerRadius`, `opacity`. See "Embedded surfaces" for macOS, Linux and Windows.
  `@mirinjs/metal`: `<Embed socket style={{ width, height, flex,
  borderRadius, opacity }} />`, named by its instance, so the connection
  lasts while it stays mounted.
- `input`: `id` (required), `value`, `placeholder`, `multiline`, `secure`
  (bullets instead of text), `mono`, `size`,
  `color`, `placeholderColor`, `background`, `padding`, `paddingLeft` and
  `paddingRight` (a side of its own over `padding`'s: a glyph drawn over the
  field's start keeps its text clear; the caret follows inside them),
  `cornerRadius`,
  `borderColor`, `focusBorderColor`, `width`, `height`, `minHeight`, `flex`,
  `fill`, `autofocus`, `onChange`, `onSubmit`, `onKey`, `onFocusChange`
  (section "Focus"), `nativeId`, `selection`
  (`{"start","end"}`), `onSelection`, `selectionColor`, `selectionTextColor`, `runs`, `highlights`
  (`[{"start","end","color","textColor"}]`), `lineNumbers` (`{"width","color"}`), `align`
  (`"right"`: a one-line field's text at its right edge, 2 px in for the
  caret; `textAlign` on the TextInput). A one-line text longer than its field
  is drawn shifted to keep the caret in view, the least move, never past
  either end of the text (`src/follow.rs`); one that fits is never shifted. The
  shift is found as the text is placed, so the letter that moves the caret out
  of view is drawn with it in view; a text at the right is checked after its
  paint, and shifts one frame later. The renderer owns the
  editing buffer, caret, selection, and focus (`window::InputState`); a
  different `value` in a later tree resets the buffer (controlled-input
  semantics), and so does a new `revision`: the caret goes to the end, or to
  `selection` when the tree has one (unless the field typed meanwhile:
  "Two writers", below). Enter submits a single-line input;
  multiline inserts a newline and Ctrl/Cmd+Enter submits.
  Two writers (`src/value.rs`, `src/field/rebase.rs`): a field's text is
  typed in the renderer and set by the app, and the two cross (a keypad
  writes "7" into a calculator's line while "*6=" is typed into it: the keys
  reach the field before the tree with the 7 does). Each side says which
  text its change was made on, by that text's hash (`textHash`, below; a
  hash and not a counter, see the end of this paragraph). A `change` is
  `{"type":"change","nodeId","value","baseHash","textHash"}`: `textHash` is
  `value`'s and `baseHash` that of the text the edit was made on (left out
  when the field cannot say: it reported no changes until now). An `input`
  takes `baseHash` too: the hash of the text the field held, as far as the
  driver knew, when its app set this `value`. Equal to `value`'s own hash,
  the value is the field's text coming back, and nothing is reset, whatever
  the field has typed since. Any other, the app wrote the value over that
  text: when the field still holds it, the value replaces it (a reset, the
  caret at its end); when the field has typed into it meanwhile and reports
  changes (`onChange`), the typing is done again to the value (a rebase),
  the caret stays with what was typed, and the result is reported as a
  `change` whose `baseHash` is the value's. A rebase reads each side's
  change as one splice of the text both knew; the typing keeps its place
  before what the app replaced, moves with the text after it, and goes
  right after the app's own text where it began inside what the app
  replaced or at the very point it wrote ("7", then "*6=": `7*6=`). The
  host finds the text a `baseHash` names among the value before this one
  and the texts it reported since (64 at most); one it no longer keeps is a
  reset. The driver's half is to drop a `change` whose `baseHash` is not
  the text its app last set or heard: the field held that text only until
  the app's value arrived, and reports the typing again on it. So the two
  end with the same text and no key lost, in either order
  (`value::tests`, 300 seeded crossings, and 300 more with the app's caret
  in every tree; `bench/field-crossing.tsx` in `@mirinjs/metal` against a
  real window, with the app saying no caret, its caret at the line's end
  and inside it). Without `baseHash` on the node
  (a driver from before it) the host does as it did: a value it reported
  itself is a late echo, any other resets and drops what was typed.
  A new `revision` is a write too (2026-11-15). An app that refuses a key
  cannot say so with its `value`, which did not change, so it bumps
  `revision` (`valueRevision`): the app wrote its value again. With
  `baseHash` that is a write over the text the driver knew the field held
  (the one with the refused key), taken as any other except that it is
  never the field's own text coming back: a field that still holds that
  text is reset to the value, and one that typed since has the typing
  carried onto it and reports it. "12x+3" typed at once into a line that
  takes no "x": the app hears "12x" and writes "12" again over it, the
  field holds "12x+3" by then, and it ends as "12+3", which the app hears
  as one change made on its "12" (`value::tests::refusal`, and the
  `refuse` rounds of `bench/field-crossing.tsx`). Before, a new
  `revision` reset the buffer whatever it held and the "+3" was lost
  (Dashi's Calculator waited 25 ms before taking a key out). So
  `revision` no longer means "drop what the field holds"; it means "this
  value is a write, though it is the same text as the last". Without
  `baseHash` (a driver from before `rebase`, or a host that was never
  told) it resets as it did. A host that carries typing over a new
  `revision` says `"revisionRebase":true` in its `protocol` line; a
  driver sends `baseHash` with a new `revision` to any host that says
  `rebase` (one from before this takes the node and resets). A host
  that does all this says `"rebase":true` in its `protocol` line (and
  names `MIRIN_METAL_REBASE`, `REBASE_MARKER`); one from before refuses a
  tree with `baseHash`, so a driver sends it only to a host that said so.
  Not covered: a `submit` carries the field's text as it was when Enter
  was pressed, crossing or not. Why a hash: it names the text itself,
  which is all an edit depends on (the same text is the same base, however
  it came about, so a value written twice is no trap), it needs no count
  kept in step on both sides across whole-tree resyncs, hidden resident
  hosts and re-made nodes, and the selection already carried it. React
  Native's `eventCount` / `mostRecentEventCount` is the counter's answer,
  and it can only drop the app's write when the two cross.
  Caret and selection (`src/field.rs`, `src/field/{keys,press,words}.rs`,
  `src/selection.rs`, `src/caret.rs`): a click puts the caret at the
  character under it (past a glyph's middle is after it), a drag selects
  from there wherever the pointer goes until the button lifts, a double
  click selects a word (or a run of spaces or punctuation) and a drag from
  it grows by words, a triple click selects the line (the paragraph in a
  multiline field), and a Shift-click extends the selection. ← → move by
  character and Ctrl/Alt+← → by word; Home and End go to the line's ends
  (the drawn, soft-wrapped line in a multiline field) and Ctrl+Home/End to
  the text's; ↑ ↓ move by drawn line in a multiline field, keeping their x,
  and past the first or last line go to the start or end. Shift with any of
  them extends the selection; without it a selection collapses to the end
  the key moves toward. A single-line field still reports ↑ ↓ to `onKey`
  (Shift+↑ ↓ select to its start or end). Backspace and Delete remove the
  selection, Ctrl+Backspace/Delete a word. Ctrl/Cmd+A selects all,
  Ctrl/Cmd+C copies the selection and Ctrl/Cmd+X cuts it to the system
  clipboard (never from a `secure` field), and Ctrl/Cmd+V pastes over it
  (line ends of any kind become `\n`, or a space in a one-line field, which
  takes a tab as a space too; other control characters are dropped);
  typing and a composition replace it too. A compositor that maps Mac keys
  (Dashi turns ❖← into Home, ❖↑ into Ctrl+Home, ⌥← into Ctrl+←) gets the
  Mac's moves from these. The selection is drawn behind the text in
  `selectionColor` (a translucent blue without it) while the field is
  focused, and its words in `selectionTextColor` over the runs when it is
  given (a theme's white on a deep selection; the host says `selectedText`
  in its `protocol` line, and one from before refuses a tree with it); no
  caret is drawn over a selection (its wash says where you are), and the
  selection's moving end is still where the keys act. The driver
  reads it through `onSelection`, `{"type":"selection","nodeId","start",
  "end","textHash"}` on every change (UTF-16 offsets into the text,
  JavaScript's string indices, `start <= end`; a composition is not part of
  them; `textHash` is the text they are into, 32-bit FNV-1a over its UTF-16
  code units, `events::text_hash`), and sets it
  through `selection` (`start` where it begins, `end` where the caret goes):
  a different `selection` in a later tree selects it, except one the field
  reported itself (a late echo, kept as `change` values are) and one made
  in a text the field no longer holds. The app makes its `selection` in
  the text it knows, and a field that typed meanwhile holds another: the
  offsets are not into it, and a caret put there would be in front of the
  keys just typed (a keypad wrote "12 +" with its caret at the end while
  "3*4" was typed: the next key landed before the 3). So a `selection`
  says which text it was made in, as a reported one does:
  `{"start","end","textHash"}`, the hash of what the field held as far as
  the driver knew when its app set it (the tree's `value` when the app
  wrote one in the same turn; the same hash for as long as the selection
  stays). A field whose text hashes otherwise leaves its caret where it
  is, and that `selection` is dropped for good, as the driver drops a
  `change` made on a text its app replaced: the field has reported its
  typing and its caret, and the app's next `selection` is made knowing
  them. This covers a rebase (the caret stays with what was typed again,
  `value::tests::caret`) and a `selection` the app moves without writing
  while a key it has not heard of is typed. A reset still selects the
  tree's `selection`, named or not; a field without `onChange` takes any
  (its driver hears no edits and cannot name its text); and with no
  `textHash` (a driver from before it) only the `selection` that comes
  with a `value` the field rebased is dropped, the rest as before. A host
  that takes it says `"selectionHash":true` in its `protocol` line; one
  from before refuses a `selection` with a `textHash`, so a driver sends
  it only to a host that said so.
  What is reported (`SelectionState::took`, 2026-11-15): what the person or
  the field did, never what the driver's own tree said. A `selection` the
  field took from the tree, as the tree said it, is the driver's own word
  and is not said back, as a `value` the driver wrote is not reported as a
  `change`: `onSelectionChange` does not fire for a caret the app set. It
  still fires for a key, a click or a drag, for typing, for the caret a
  rebase kept, for the caret a reset put at the end of the text by itself
  (a new value with no `selection`), and for a `selection` the field could
  not take as said (past the end of the text, inside a character: it says
  where it put it). A `selection` dropped as late moves nothing, so there
  is nothing to say: the driver has heard the field's caret already. Why:
  an app that mirrors what it hears into `selection` (a controlled
  selection) sent the report of its own caret back, and when its caret
  crossed one the person moved (← pressed as the app set a caret), each
  was taken for the other's next move, reported, mirrored and taken
  again, without end: 117,000 `selection` events in three seconds, a core
  pinned for as long as the window lived. Now the app's caret is taken in
  silence, the person's is reported once and mirrored once, and the two
  rest on it (`value::tests::echo`, and the `chase` rounds of
  `bench/field-crossing.tsx`). React Native is the same on iOS (a
  `selection` from JavaScript is set without telling the delegate, so no
  `onSelectionChange`) and not on Android, where `setSelection` runs the
  selection watcher and a focused field reports it; an app that needs to
  know its `selection` was taken has it in its own state. A host that
  does this says `"noSelectionEcho":true` in its `protocol` line. The host
  names `MIRIN_METAL_SELECTION` (`SELECTION_MARKER`) for a driver checking
  for a caret and selection at all.
  Highlights and line numbers (`src/marks.rs`): `highlights` washes each
  range (UTF-16 offsets into the text, as `selection`'s) in its own color
  behind the glyphs, under the selection, whether or not the field has the
  keyboard (find's matches, the current one deeper), and draws its words in
  its `textColor` over the runs when it has one (a theme's white on a deep
  wash; the selection's words still go on top; the host says
  `highlightText` in its `protocol` line, and one from before refuses a tree
  with it); an input method's
  composition at the caret pushes later ones along. `lineNumbers` gives a
  multiline field (never a `secure` one) a gutter `width` px wide at its
  left, added to its `padding`: each line (from the start or a line break,
  not a soft wrap) has its number, counting from 1, in `color` and the
  field's own font and size, at its first drawn row, its right edge 10 px
  (`LINE_NUMBER_GAP`) before the text. Neither is part of the laid-out text
  (it lays out the same with or without them), and both are painted only
  where the field shows through its clip, so a long document in a scroll
  view pays only for what is on screen. A press in the gutter places the
  caret at the start of the line beside it. Ctrl/Cmd+V pastes from the system clipboard. Tab / Shift+Tab move focus
  to the next or previous input or `focusable` view (section "Focus"). Input methods (Fcitx 5, IBus;
  text-input-v3 on Wayland) work in every field, single-line or multiline,
  in a window or on a layer surface: the focused field is GPUI's input
  handler (`src/ime.rs`), its composition shows underlined at the caret and
  is not part of the value (no `change` until a commit, which inserts at the
  caret, in place of a selection), and the caret's rectangle goes to the
  compositor so the candidates open under it, wherever a click or a key put
  it. A click while composing makes the composition text where it shows
  first. Plain typing is unchanged: keys still arrive as
  keys (`src/field.rs` edits for both).
  Styled runs (`src/runs.rs`): `runs` is a list of `{"start","end"}` (UTF-16
  offsets into the value, as the selection's) with how that text is drawn:
  `color`, `background` (a wash behind it), `weight`, `italic`, `underline`,
  `strikethrough`, `size`, `press`, and `mono` (`true`: the run in the
  monospace family, code in a note; `false`: in the body font, inside a
  monospace field). The value stays plain text; runs only
  change how it is drawn, so the caret, the selection and every edit work as
  in plain text (a Markdown note drawn formatted as it is typed: its
  `**bold**` bold, its markers faded). Where runs overlap the later one wins,
  attribute by attribute, and a composition's underline is drawn over them.
  `size` draws the whole paragraph (or paragraphs) the run is in at that
  size, in a multiline field: GPUI lays a line out at one size, so mirin's
  GPUI fork shapes each paragraph at its own (`StyledText::
  with_paragraph_sizes`), and the caret, the selection's wash, ↑ ↓ and the
  pointer follow each line's own height. A press on a run with `press` (a
  checkbox in the text) leaves the caret where it was and is reported:
  `{"type":"runpress","nodeId","run","offset","shift","ctrl","alt","meta"}`,
  the run's index in `runs` and the offset nearest the pointer (where a
  click would have put the caret). A placeholder and a `secure` field draw
  plain. At most 8192 runs are drawn. The host names `MIRIN_METAL_RUNS`
  (`RUNS_MARKER`) for a driver checking for this; an older host refuses a
  tree with `runs`. A run's family goes to the text as a family override
  (`StyledText::with_font_family_overrides`; GPUI's highlights carry no
  family), which mirin's sumi cuts at the override's edges: Zed's changed
  only the text runs that lay wholly inside one, so code inside a bold run
  kept the body font. The host names `MIRIN_METAL_RUN_FONT`
  (`RUN_FONT_MARKER`); an older host refuses a tree whose runs carry `mono`. A `secure` field takes no input
  method: while it (or nothing that takes text) has the keyboard, text input
  is off, so what is typed there never reaches one. The host names
  `MIRIN_METAL_IME` (`IME_MARKER`) for a driver checking for this.
- `image`: `src` (an absolute path), `width`, `height`, `fill`,
  `cornerRadius`, `cover`, `opacity`, `onError` (with an `id`). The engine
  reads the file off the frame and decodes PNG, JPEG, GIF, WebP, BMP and
  ICO by what its first bytes say, whatever its name; a file that is none
  of those is taken for an SVG document, which is drawn at the size it
  states and then scaled as a picture (soft when shown larger: `svg` nodes
  draw markup sharp). Anything else is drawn as nothing: AVIF, HEIC and
  TIFF (no decoder is built in), a file that is no picture, one that is
  not there (tried 2026-11-15: `src/media/image_tests.rs`,
  `bench/image-check.tsx` in `@mirinjs/metal`). An image with `onError`
  then tells the driver, once for each `src` that fails:
  `{"type":"imageerror","nodeId","value"}`, `value` being `no such file`,
  `not a file`, `the file cannot be read` or `not an image the host can
  decode` (`src/media.rs`: the engine asks an image for its stand-in when
  loading failed, and that is when it is told). A host that does this says
  `"imageError":true` in its `protocol` line (and names
  `MIRIN_METAL_IMAGE_ERROR`, `IMAGE_ERROR_MARKER`); one from before refuses
  a tree with `onError`, so a driver says it only to a host that said so.
  A file that failed stays failed for the host's life: the engine keeps a
  path's result, so a file written later under the same path is not read
  again.
- Raw keys and the wheel: a view with `onKeyDown` (and an `id`) takes the
  keyboard when it first appears and whenever it is pressed, and emits
  `{"type":"keydown","nodeId","key","text"?,"ctrl","alt","shift","meta",
  "repeat"}` for every key (GPUI's key name, the text it types, Super as
  `meta`); the key stops there. `onWheel` emits `{"type":"wheel","nodeId",
  "dx","dy"}` in lines (pixel deltas divided by the line height). For views
  that handle input themselves, like Dashi's terminal; such views are never
  virtualized rows.
- Height transitions: a view with `heightTransitionMs` (and an `id`) follows
  its content height over that many ms (ease-out cubic, `1 − (1 − t)³`,
  capped at 1000) instead of jumping when the content grows or shrinks; its
  content is clipped meanwhile, and its first frame is drawn at the natural
  height (appearing doesn't animate). The renderer draws the view inside a
  block clip whose height it eases, measuring the content after each layout
  (`src/height.rs`), so the view's own `flex`/`grow` have no effect and a
  shadow it casts is cut: put it on a content-sized view inside the one with
  the shadow. Absent or 0 changes at once. A driver that turns motion off
  (Reduce Motion) leaves it out.
- Motion: a view with `transitionMs` (and an `id`) whose offsets (`top`,
  `left`, `right`, `bottom`) or `opacity` change in a new tree moves to
  them over that many ms (ease-out cubic, capped at 1000), from where it is
  drawn, instead of jumping (`src/motion.rs`): a sidebar sliding in from
  the window's edge is one tree, not a frame each. The host asks for the
  display's frames only while a view moves and for none once it arrives.
  The eased values are the view's layout offsets, so hit testing, the
  `onLayout` bounds and a `material` view's pane (painted from that frame's
  bounds, "Glass (Dashi)") follow the drawn place, not the target; a view
  moved out of the window draws nothing there and sends no pane. The first
  frame stands at the view's values (appearing doesn't animate); a change
  midway turns from the drawn place over the new tree's `transitionMs` (a
  driver may move in slower than out); an offset that comes or goes jumps.
  Under Reduce Motion and under a check (`MIRIN_METAL_CHECK=1`) a change
  jumps to its end. A moving view is never part of a retained subtree
  (`retain.rs` `pure_view`). With `MIRIN_METAL_TRACE=1` the host traces
  each motion's start and its arrival with the frames it drew. A host that
  does this says `"motion":true` in its `protocol` line (names
  `MIRIN_METAL_MOTION`); one from before refuses a tree with
  `transitionMs`. `@mirinjs/metal`: `transitionMs` on a view's style.
- Colors are `#RGB`, `#RRGGBB`, or `#RRGGBBAA`.
- Events: `{"type":"press","nodeId","shift","ctrl","alt","meta"}` (the
  modifiers held, Super as `meta`; all false for Space or Enter on a focused
  view; `contextmenu` carries them too), `{"type":"change","nodeId","value",
  "baseHash","textHash"}` (the text it was typed on and its own, "Two
  writers" above),
  `{"type":"submit","nodeId","value"}`, `{"type":"selection","nodeId","start",
  "end","textHash"}`, `{"type":"runpress","nodeId","run","offset","shift","ctrl","alt",
  "meta"}` (styled runs, above), `{"type":"scroll","nodeId","x","y",
  "contentWidth","contentHeight","width","height"}` (a scroll view's offset,
  "Scroll views" below), `{"type":"layout","nodeId":"root",
  "nodes":[{id,x,y,width,height}]}` in reply to a layout query, and
  `{"type":"frame","nodeId":"root"}` once a newly opened window has painted its
  first frame (once per open; a driver times an open with it), and
  `{"type":"visibility","nodeId":"root","visible"}` when the compositor
  suspends the window or stops (section "Visibility"), and
  `{"type":"typing","nodeId":"root","typing"}` when a text field takes the
  keyboard (`true`) or the last one lets it go (section "Focus"),
  `{"type":"focus","nodeId","focused","visible"}` to a field or view with
  `onFocusChange` (section "Focus"), and
  `{"type":"accessaction","nodeId","value"}` (`increment` or `decrement`) to
  a view with `onAccessAction` (section 4, "Accessibility").
- Opening: a host started with its window (not `MIRIN_METAL_DEFERRED`) opens
  it on the driver's first tree, so the first frame the compositor shows is
  the app. It used to open at once on a dark stand-in (`#111114`) and show
  that until the first tree arrived and painted: about a second of a black
  window for an app slow to render its first tree. A title sent before the
  tree is the one the window opens with; simulations wait for the window. If
  no tree comes within 2 s, or the driver goes away first, the window opens
  on the stand-in. Desktop surfaces (layer shell, the lock screen) still
  open at once: a lock screen must lock now, and a layer surface's stand-in
  is transparent. With `MIRIN_METAL_TRACE=1` the host logs how long the
  window waited and `first content frame painted, N ms after the host
  started` (or `first placeholder frame …` when it opened on the stand-in).
- Simulation (checks and tools): a stdin line `{"sim": ...}` instead of a tree.
  `{"kind":"click","id"}` / `{"kind":"click","x","y"}` focuses an input (its caret stays where it was) or
  fires a pressable view's `press` (resolved against the painted bounds;
  GPUI's mouse dispatch is crate-private, so hit-testing is approximated),
  `{"kind":"key","keystroke":"ctrl-enter"}` and `{"kind":"type","text"}` go
  through GPUI's real keystroke dispatch, `{"kind":"layout"}` asks for bounds
  (only nodes painted in the latest frame), `{"kind":"scroll","id","dy","dx"}`
  scrolls a scroll view down and across (`dx`, optional) or a virtualized
  list down, `{"kind":"focus","id"}` gives
  a field or `focusable` view the keyboard without pressing it (a screen
  reader's focus), `{"kind":"settext","id","text"}` puts `text` in a field
  in place of all it holds and `{"kind":"inserttext","id","text"}` in place
  of its selection, as typing it would (`onChangeText`; the keyboard stays
  where it is; a host with `"fieldText": true`), and `{"kind":"move","id"}` / `{"kind":"move","x","y"}`
  moves the pointer there through GPUI's real mouse dispatch, so
  `hoverBackground` and `onHover` respond (`hover` only reports `onHover`).
  `{"kind":"down","id"}` / `{"kind":"down","x","y"}` presses the left
  button there and `{"kind":"up"}` lets it go where the pointer is, through
  GPUI's real mouse dispatch: a `pressedBackground` shows between the two,
  and an `up` over the view pressed is a click (`press`; a host that says
  `stateLooks`). `{"kind":"accessaction","id","action"}` is a screen
  reader's `increment` or `decrement` of a view with `onAccessAction` (a
  host that says `accessRoles`).
  `{"kind":"window","action":"deactivate"}` makes the window count as not
  the active one, as when another window takes the keyboard, and
  `"activate"` as active again (`Window::simulate_active_status` in sumi):
  the window is drawn again, a focus ring shows only in an active one, and
  a screen reader hears the change. A simulation that changes nothing draws
  nothing; outside check mode the compositor's next word replaces it. A
  host that takes the two says `"activation":true` in its `protocol` line
  (and its binary names `MIRIN_METAL_ACTIVATION`); one from before logs
  `sim window: unknown action` and stays as it was. (`"zoom"` and
  `"minimize"` are the title bar's.)
  `{"kind":"settle"}` is answered with
  `{"type":"settled","nodeId":"root","quiet":true}` once the window has
  settled: every tree, patch, size and simulation sent before it is applied
  (after one of those the host first stands aside for the window's own
  tasks: a resize on Wayland ends in one), a frame with them is drawn, and
  the window waits for no other (no view is dirty, no animation asked for a
  frame). `quiet` is false when it still waited after 20 s, or after a
  minute of animation under a check, and when there is no window to settle
  (hidden; the simulations queued are dropped). A `settle` is about what
  was sent before it: every line after it (a patch, a size, a simulation)
  waits, in order, until it is answered. With `MIRIN_METAL_TRACE_SCENE` the
  event also carries `scene`, the digest of the last frame drawn, and under
  a check `frames`, a digest of every frame drawn to settle, in order
  (`"0"`: none). A host that takes it says `"settle":true` in its
  `protocol` line (and its binary names `MIRIN_METAL_SETTLE`); one from
  before refuses the line. What the app does in answer to the events before
  `settled` (a press that sets state) is applied after it: a check asks
  again once its driver is done, until a round brings nothing new
  (`bench/layout-check.tsx`).
- Check mode: `MIRIN_METAL_CHECK=1` in the host's environment, for a window
  a check drives (`src/check.rs`). The window hears only simulated input
  from its first draw. The host enables this inside the window builder
  because sumi draws the root before returning the window handle. A real
  pointer over the opening window cannot cause a hover event. The simulated
  pointer starts at the origin until a move and returns there on resize.
  Whether the window is the active one and
  whether the pointer is over it are the platform's word too and are not
  heard: the window counts as active, with no pointer over it, for as long
  as the check lasts (a focus ring shows, as in a window a person is
  using), unless the check itself says otherwise: the `deactivate` and
  `activate` window simulations are how a check sees an inactive window. A compositor gives and takes the keyboard when it likes, for one
  when a second window opens beside the first, and each such change drew
  the window again: `scene browser @1.25` then found one frame more in one
  host than in the other, 4 runs of 6 in Dashi's VM, with the frame each
  settled into the same every time. Animations (a scroll bar's fade,
  `heightTransitionMs`) read a clock that only `settle` moves, 250 ms for
  every frame an animation asked for, so they run through their frames at
  once (a scroll bar: shown three frames, part faded, gone) and end the
  same on every run. And from its first `settle` on the window is drawn
  only by `settle`, which draws the frames it waits for itself instead of
  waiting for the compositor to ask for each (a nested compositor asks
  about once a second); a frame request from the compositor only shows the
  last one drawn. With what follows a `settle` held until its answer, the
  frames a window draws are then the same on every run, however busy the
  machine and however fast its driver answers, so a check can compare all
  of them (`frames`), not only the one it settles into. With
  `MIRIN_METAL_TRACE_SCENE=1` the per-frame `scene` trace line is left out
  (the `settled` event has the digests). Without check mode `settle`
  answers as well, at the pace frames come.
- Grid: `grid` lays children out as a CSS grid (taffy) with `gridColumns` /
  `gridRows` track lists (a number is px; `"1fr"`, `"25%"`, `"auto"`,
  `"min-content"`, `"max-content"`; `{"min","max"}` is `minmax`), item
  placement `colStart`/`colEnd`/`colSpan`/`rowStart`/`rowEnd`/`rowSpan`,
  `justifyItems`/`justifySelf` (inline axis; `align`/`alignSelf` are the block
  axis), and per-axis `gapX`/`gapY`. Tracks are parsed strictly. Explicit
  track lists and inline-axis alignment come from mirin's GPUI fork.
- Strings placed directly in a view (a component returned one) render as
  text in the view's `textStyle` (`@mirinjs/metal`) instead of being dropped.
- Virtualized lists: a vertical `scroll` view with 64 or more rows in a plain
  column layout (stretch alignment, no wrap, no own interaction) renders as a
  GPUI `list`. The rows may sit inside up to four layout-only wrappers (only
  padding, gap, and flex; e.g. `<ScrollArea><div className="p-4">…`), whose
  padding is added to the list's. Only rows near the viewport are laid out and painted, each read
  from the tree as it is built; row heights are cached across frames, and a new
  tree invalidates only the rows that changed. The 400 px of rows below the view
  are built ahead only where that can matter: a row that holds nothing but views,
  texts, vectors and dots is counted at the height of the rows in view, while
  those are all one height, and built when it shows (`List::count_unseen`).
  Horizontal padding moves onto each row, vertical padding
  scrolls with the rows.
- Scroll views (`scroll`, `scrollX`, and virtualized lists):
  - **Range.** A view scrolls exactly to the end of its content: taffy's
    content size for the view (its children's margin boxes and what overflows
    them visibly, then its end padding), plus its end border, less its size
    (`Window::layout_scroll_extent` in the GPUI fork). GPUI measured the span
    between its children's border boxes, which dropped the last child's end
    margin and the border, and counted the top padding twice once the bar's
    canvas sat at the view's corner (Software's pages scrolled 22 past their
    end). The offset is clamped to the range every frame, so a window that
    grows (maximized, full screen, tiled) or content that shrinks leaves the
    view at its new end, never past it.
  - **Content keeps its length.** A child of a view that scrolls along its
    direction keeps its length there and the view scrolls, as React Native
    lays a ScrollView's content out: CSS's `flex-shrink: 1` squeezed any
    child whose least length is small (one that clips, `overflow: hidden`,
    has none) or that taffy underestimated (wrapped pills), cutting its end
    off. A child that says `flex`, `flexGrow` or `flexShrink` (sent as
    `shrink: true`) still does as it says.
  - **The wheel** scrolls the innermost view under the pointer that can still
    move that way; at its end the turn goes on to the view around it. Every
    view used to take every turn, so a list scrolled with its page.
  - **Painted on pixels.** A view's offset keeps its fraction: a touchpad's
    steps of a third of a pixel add up, and the scroll bar, the range and
    the ends are what they were. Its content is painted at that offset
    rounded to device pixels, as browsers do (`Window::set_scroll_snap` in
    the GPUI fork; a list rounds its whole offset, not the part inside its
    first row), and what is painted is what is hit: a press lands on the
    node drawn under it. The ends are where they were: a view's range is
    whole device pixels (taffy lays out in them), and an offset at the very
    end is painted as it is. Content between pixels blurred, and no row
    landed a whole number of pixels from where it was, so every row in view
    was drawn again each frame (section 5b). (`MIRIN_METAL_SCROLL_SNAP=0`
    painted at the offset itself, for comparing the two, on the gpui 0.2.2
    build; sumi always paints at whole device pixels and the switch is gone.) A
    whole-pixel scroll paints what it did. What the app hears of a scroll
    position (below) is the offset, not where it was painted.
  - **Read and written by the driver** (`src/scroll.rs`). A scroll view
    with `onScroll` (a virtualized list too) tells the driver where it
    stands whenever its offset changes, whoever moved it (the wheel, its
    bar, the driver, content that got shorter): `{"type":"scroll","nodeId",
    "x","y","contentWidth","contentHeight","width","height"}`, the offset
    from the content's start (never negative, fractions kept), the
    content's size and the view's own. A view starts at 0, 0 and says
    nothing until it leaves it; one that starts listening later says where
    it is then. The view is looked at as it is drawn (the scroll bar reads
    the same geometry), so there is at most one event a frame, and with
    `scrollThrottle` (ms) at most one every so many ms: the offset the view
    ends on is always told, by a timer when no frame comes (under
    `MIRIN_METAL_CHECK` nothing is held back, so a `settle` has nothing
    left to wait for). The driver writes it with two lines:
    `{"scrollTo":{"id","x","y"}}` puts scroll view `id` at an offset (an
    axis left out stays; the view keeps it in its range as it is next
    drawn, so a tree that grew the content and the offset into it may come
    in one turn), and `{"scrollIntoView":{"id"}}` scrolls every scroll view
    around the view or input `id`, innermost first, the least that shows it
    whole: nothing when it shows, to its start when it is longer than the
    view (the DOM's `nearest`). A node's place is what the last frame
    painted, so one that came with the turn's tree is shown once a frame
    has drawn it (two frames at most are waited for), and it is looked at
    again until a look moves nothing (six frames at most). Both lines are
    applied after the trees and patches sent before them, and neither is
    lost for coming before the view is drawn (2026-11-15): an app scrolls a
    view in an effect of the commit that mounts it (a calendar's hours, at
    the morning), so the line arrives right behind the patch. A scroll
    view's state was made as it was first drawn, and a `scrollTo` for one
    not drawn yet was refused (`no scroll view with id`): the state is now
    made by the line, and the view's first frame is drawn at the offset,
    kept in its range. A long list has no length before a frame has laid
    it out, so its offset is kept and it is put there in the frame after
    (the newest offset asked, when several were). Lines sent while no
    window is shown (a deferred host before its `open`, a resident one
    while hidden; the newest 64) are kept and done as the window opens:
    it opens scrolled. A window opened again without them starts every
    view at its start and tells nothing: the app that hid it knows. A host
    that does this says
    `"scroll":true` in its `protocol` line (and names `MIRIN_METAL_SCROLL`,
    `SCROLL_MARKER`); one from before refuses a tree with `onScroll` and
    both lines, so a driver sends them only to a host that said so.
  - **A list the driver reads or scrolls counts all its rows.** A
    virtualized list knows a row's height once it has laid it out and
    counts the others as nothing: its range is the rows it has seen, its
    offset counts only those above it, and a row far away is reached a
    screen at a time. A person scrolling never notices; a driver would (an
    offset that is not where the content is, `scrollIntoView` creeping
    there). So a list with `onScroll`, or one the driver has sent a
    `scrollTo` or a `scrollIntoView` into, counts the rows it has not laid
    out at the height of one it has (`list::estimate_rows`, GPUI's
    `with_uniform_item_height`), once for a width. From then on its
    length never falls behind its rows (2026-11-15; before, a row whose
    props changed lost its height until it was laid out again, and a file
    list changes rows whenever its selection does: Dashi's Files, wheeled
    to 1200, said 0 after Select All, and a marquee's step to 98 landed at
    722): a row that changes keeps the height it had, measured or
    estimated, until it is laid out again (`list::invalidate_changed`,
    GPUI's `remeasure_items` where a list nobody reads is spliced); rows
    that come are counted, in the turn they come, at the height the others
    were (`list::count_new`); rows that go take their heights with them.
    Rows of one height, a file list's, are counted exactly, wherever the
    list is sent. Rows of several heights: every row the list has laid out
    counts at its own height, for good, so a list read from its start is
    exact; rows it has never laid out count at the estimate, so an offset
    past them is the estimate's (within the difference, times the rows
    skipped), and as they are laid out the offset told moves to the truth
    while what is drawn does not move at all (the list holds its place by
    the row at its top, not by pixels). A row brought in by
    `scrollIntoView` from far away is first placed by those estimates and,
    once it and its neighbours are laid out, put at the edge it came by.
    The end is the end, whatever the estimate (2026-11-17): an offset at
    a list's end (`scrollTo` past it, `scrollToEnd`) and the wheel taking
    a list down to its end anchor it after its last row, so the layout
    walks back from there (GPUI's `scroll_to_end`). Before, the offset
    went into the length as estimated, and when the rows there were
    taller than the estimate the list stopped short: a launcher detail of
    105 Markdown blocks scrolled to its end showed half its last paragraph
    (`sumi` `list::mirin_end_tests`).
    What it costs a list of 5,000 rows when one row's props change
    (`list::tests::what_a_changed_row_costs_a_long_list`, release): 0.41
    ms, as the splice before it (0.41 ms; 0.11 of it is finding the rows
    that changed, by comparing them); no row is visited to count it. The
    list's own copy of the rows now takes only the rows that changed (0.1
    µs for one) where every tree copied all of them (2 ms). Counting every
    row again, which this does only when rows come, is 0.12 ms. Lists
    nobody reads or scrolls are as they were.
  - **The scroll bar** (`scrollbar.rs`) is an overlay, as on macOS: a thumb 6
    wide along the right edge (and the bottom, for `scrollX`), drawn over the
    content, with no room kept for it. It shows while the view scrolls and
    while the pointer is in the 14 px band at the edge, then fades. Shown, it
    takes the pointer (not the wheel) from the content under it: the thumb
    drags, a press on the track pages (the view less 24). Hidden, it takes
    nothing. It is a zero-size canvas child that reads the view's geometry at
    prepaint, so it never counts toward the content.
  `@mirinjs/metal` exposes this as `testID` props, `transport.simulate()`,
  `root.nodeId(testID)`, and `root.lastTree()`; Anko's `apps/metal/check.ts`
  is the worked example.

The TypeScript side (`packages/metal/src/lib/serialize.ts`) maps React
Native-style props: `<View style>` (`flex`, `alignItems` (with `"baseline"`: a row's items line
up by their first line of text, so small text beside larger text shares its baseline; GPUI's
text names its first baseline to mirin's taffy fork, `set_first_baseline`), `justifyContent`,
`overflow: "scroll" | "hidden"`, `hoverBackgroundColor`, …), `<Text
numberOfLines={1} style={{ fontWeight, fontFamily: "monospace" }}>` (a one-line text is as wide
as its box and cut with an ellipsis, so two of them side by side in a row each ask for the whole
row and get half of it, whatever their words: put each in a `<View style={{ flexShrink: 0 }}>` to
keep its own width, or give one `flex: 1`; nothing is kept from a text's earlier words, each
frame measures the words it has: `render::one_line_tests`),
`<TextInput value onChangeText onSubmitEditing onKeyPress multiline autoFocus style>`
(`onKeyPress` reports Escape, and ArrowUp and ArrowDown in a single-line field,
for list navigation), React Native's `selection` (`{ start, end }`, controlled),
`onSelectionChange` (called with `{ start, end }`; a selection the field made
in a text the app has since replaced, which arrives late, is not passed on:
`lib/field-texts.ts` follows what each field holds, from its `change` events
and the values the app sets, and checks the event's `textHash` against it;
the exported `textHash(text)` hashes as the host does, for a stand-in host in
an app's checks; and a `selection` the app sets goes out with the hash of the
text it was made in, to a host that said `selectionHash`, so one set while
keys the app had not heard of were typed is not taken and the caret stays
behind them: an app can say its caret with every text it writes, at its end
too; it is called for what the person or the field did, a key, a click,
typing, a rebase's caret, and not for a `selection` the app set, on a host
that says `noSelectionEcho`), `onChangeText` (never called with a text typed on a value the
app has since replaced: `lib/field-texts.ts` drops a `change` whose `baseHash`
is not the text the field holds as far as the driver knows, and every field's
node says which text its `value` was set over, to a host that said `rebase`;
an app that wants to merge by hand hears every `change`, with both hashes, on
`transport.onEvent`), `valueRevision` (bump it to write `value` again after
refusing an edit: the keys typed after the refused one are typed again on
`value` and heard, on a host that says `revisionRebase`) and
`selectionColor` and `selectionTextColor` (send it to a host whose
`protocol` line says `selectedText`: `useHostProtocol()`) on it,
`runs` (`TextRun`: `start`, `end`, `color`, `backgroundColor`, `fontWeight`,
`fontStyle`, `textDecorationLine`, `fontSize`, `press`, `fontFamily`:
`"monospace"` or `"default"`) and `onRunPress`
(called with `{ run, offset, modifiers }`),
`highlights` (`TextHighlight[]`, `{ start, end, color, textColor }`; an empty list sends
nothing; send `textColor` to a host whose `protocol` line says `highlightText`), `lineNumbers` (`{ width, color }`) and `focusNextOnSubmit` (Enter
also moves the keyboard on, as Tab does, in the host, so keys typed right
after land in the next field: a title, then its body), `submitBehavior`
(`"submit"` makes Enter submit a multiline field instead of breaking its line:
a title that wraps but is one paragraph; Ctrl/Cmd+Enter always submits) and `tabBehavior`
(`"insert"` makes Tab type a tab in a multiline field instead of moving the keyboard on: a text
editor's document; Shift+Tab still moves it back and Ctrl/Cmd+Tab on) and `onShiftTab` (with
`"insert"`: Shift+Tab is the app's, a list item outdented, the keyboard staying, and
Ctrl/Cmd+Shift+Tab moves it back; wire `shiftTabKey`, the event a `key` of `"Shift+Tab"`; the
host says `shiftTabKey` in its `protocol` line) and `tabSize` (how far
apart the tab stops are, in `0`s of the field's font: 4 unless given; see "Tab stops"); a run's `color` may be
translucent (GPUI blends a highlight's color over the text's, so the host
sends it opaque with its alpha as a fade),
and `TextInputDefaults`, a context whose value (`{ selectionColor,
selectionTextColor }`) every `<TextInput>` below it takes unless it sets its
own (a theme gives fields its selection's colours once), and
`<ScrollView>` (a scrolling `<View>`), whose offset the app reads with React
Native's `onScroll` (called with `ScrollInfo`: `contentOffset`, `contentSize`,
`layoutMeasurement`, without a `nativeEvent` around them) and
`scrollEventThrottle`, and writes through its `ref`, a `ViewHandle`:
`scrollTo({ x, y })` (no `animated`: it jumps), `scrollToEnd()`, and on any
view `scrollIntoView()`, which shows it in the scroll views around it (React
Native has no such method; the DOM's name and its `nearest`). Both work on
any `<View>` that scrolls. The handlers are sent, and the lines written, only
to a host whose `protocol` event says `scroll`; on an older one `onScroll`
never fires and the methods do nothing. A file browser's area selection is
the case it was built for (Dashi's Files): `onLayout` says where the scroll
view is in the window, `onScroll` how far its content has gone under it (a
wheel during the drag included), so the rectangle stays anchored to the
content; `scrollTo` scrolls it at the edges and `onScroll` says where that
ended; `scrollIntoView` follows the keyboard's selection
(`bench/scroll-check.tsx` checks each against what the host painted), and
`<Image source resizeMode style onError>`: React Native's `onError`, called
with `{ error }` when the host could not draw the file, so an app falls back
without reading the file's bytes itself (an image that listens always has an
id; the handler is said only to a host whose `protocol` event says
`imageError`).

### Patches

After its first whole tree, a driver sends only what each commit changed,
and the host changes the tree it keeps in place (`src/patch/`). What a patch
costs to send, parse and apply follows the change, not the tree: on the 15k
node stress bench a card's highlight is ~0.2 KB instead of 1.3 MB (5b).

- **Negotiation.** A host that takes patches says so on stdout as it starts,
  before anything else: `{"type":"protocol","nodeId":"root","patches":1}`
  (`PATCH_PROTOCOL`; the binary also names `MIRIN_METAL_PATCHES`; the line
  says `"settle":true` too, for the `settle` simulation, `"rebase":true` for
  a field's `baseHash`, `"selectionHash":true` for a `selection`'s
  `textHash`, `"revisionRebase":true` for typing carried over a new
  `revision`, `"scroll":true` for a scroll view's offset,
  `"imageError":true` for an image's `onError`, `"opaqueSurface":true`
  for a surface's `opaque`, `"focusCommands":true` for the `focus` and
  `blur` lines, `"focusEvents":true` for `onFocusChange`,
  `"groupEnds":true` for Home and End in a focus group,
  `"accessRoles":true` for the roles, states, values, relations and
  `onAccessAction` of section 4, "Accessibility", and `"stateLooks":true`
  for the looks of a pressed or hovered view). A driver
  patches only a host that announced a version it speaks; until then, and
  for a host that never announces (older ones), it sends the whole tree on
  every commit, as before. Switching, it sends the whole tree once more, now
  with ids on every node. A transport that knows its host says this first
  (`spawnNativeHost`'s, `lib/handshake.ts`) holds the driver's commits until
  the host has said it, or 250 ms have passed with nothing (a host from
  before patches), and sends the tree once, with ids; other transports send
  at once as above. `spawnNativeHost` keeps the word and says it again to a
  listener added later, so a tree rendered into a host kept warm (spawned
  long before, `MIRIN_METAL_DEFERRED`) goes at once and is patched too. An older driver never patches, so a new host takes
  its whole trees as before. An old host given a patch line would refuse it
  (a line it can't parse), never draw it wrong; the announcement keeps a new
  driver from sending one.
- **Values the host cannot read.** The host parses a line strictly and drops
  one it cannot read, whole, without a word to the driver, so the driver
  never writes one (`lib/wire.ts`): a number that is not finite (`NaN`,
  `Infinity`) and a `null` are left out, so the field is at its default (a
  list holding one is left out whole: its entries are read by position), and
  half of a surrogate pair in a string goes out as U+FFFD. (JSON would write
  `null` for the first two and a `\ud83d` escape for the third; the host
  takes neither.) The driver checks the delimiters around `null` in compact
  JSON before rewriting a line. A terminal printing the word `null` can
  send its grid in one pass. Text such as `[null]` still takes the slower
  path and keeps its contents. The host still does not answer a line it rejects with
  `resync`: a third-party driver that sends one is out of step until a later
  patch fails to apply.
- **Suspense.** A boundary shows its fallback and then what it waited for.
  Content hidden while it stays mounted (a boundary that suspends again, a
  hidden `<Activity>`) stays drawn: the protocol has no hidden node yet, and
  the driver says so once on the console.
- **Ids.** Every node has an id: views and inputs their `id`, and a
  patching driver also gives `text`, `svg` and `image` nodes an `id` prop
  (only patches address them by it; they take no events). `@mirinjs/metal`
  uses each host instance's number, and `r1`, `r2`, … for a string placed
  directly in a view (a text node of its own). Ids are unique in the tree,
  and the root has one, or no patch applies.
- **Lines.** `{"patch":[op, …]}`, ops applied in order as one update:
  - `{"op":"insert","parent":P,"before":B?,"node":N}`: the new subtree `N`
    (a node as in a whole tree, children included) under the view `P`, in
    front of its child `B`, or last without `before`. Every id in `N` is new.
  - `{"op":"move","id":C,"parent":P,"before":B?}`: the node `C` already in
    the tree, with its subtree, under `P` before `B` (a keyed reorder; React
    only reorders within a parent, but the host allows another one, never
    inside `C` itself).
  - `{"op":"remove","id":C}`: `C` and its subtree go (never the root).
  - `{"op":"set","id":C,"node":N}`: `C`'s own props, and a text node's
    strings, become `N`'s; `N` keeps `C`'s type and id. A view keeps its
    children (`N` has none); every other node is replaced whole.
  Parsing is strict (`deny_unknown_fields`, unknown ops refused), and so is
  applying: an unknown id, a `before` that is not a child of the parent, a
  parent that is not a view, an id already in the tree, a set that changes
  a type or an id. A root that is replaced (another host type, another root
  component) goes as a whole tree.
- **Resync.** A patch applies whole or not at all: when an op fails, the
  ops before it are undone (`patch/undo.rs` keeps how to take each back),
  so a frame never shows half a commit. The host logs `patch refused` on
  stderr, sends `{"type":"resync","nodeId":"root","value":reason}`, and
  drops every patch until a whole tree comes (they were made against a tree
  it doesn't have); the driver sends one at once (`lib/tree-sync.ts`).
  Patches before the window opens, or while a resident host's window is
  hidden, apply to the tree it keeps for the next open.
- **The runtime spec's v2.** `docs/metal/spec.html` §7 sketches the FFI
  protocol's batches (`create`/`append`/`insert`/`update` with set and unset
  lists, `ctx` for UI contexts, a length-prefixed commit). This stdio form
  is its first step and differs: ops are objects, a set sends a node's
  whole props (a node's head is small; a key-level diff can come with the
  binary encoding), and there is no `ctx` yet. The ids, ordering,
  atomicity, strictness and the whole-tree fallback are the same.
- **What changed, for the renderer.** Every update (a whole tree, a patch)
  has a generation, one more than the last (`Document::generation`).
  `Document::own_generation(id)` is the update a node's own props, text, or
  list of children last changed in, and `subtree_generation(id)` the update
  anything at or under it did; a whole tree changes every node, and an id
  the document doesn't know answers the newest generation. The renderer
  keeps what it built for a subtree whose generation it has already drawn.
  The host's own state follows the same way: after a patch it walks the
  tree only for what the patch could concern (`patch::Touched`: fields,
  key views, the Tab order, scroll views, height transitions, virtualized
  lists, whose rows are refreshed when their list's generation moves), and
  a field whose props changed is brought in line by itself.
- **Trace.** With `MIRIN_METAL_TRACE=1` the host logs `line parsed (N KB)
  in Xms` for every line, then `tree applied in Xms` for a whole tree or
  `patch applied (N ops) in Xms` for a patch (`bench/stress.tsx` reads
  both). Every frame logs `render WxH took Xms, frame Xms, retained
  subtrees N built, N redrawn (N apart), N reused, N moved, N skipped`
  (section 5b says what each is), and with `MIRIN_METAL_TRACE_SCENE=1` also
  `scene <digest>`: a digest of the frame's primitives and hitboxes, for
  comparing what two hosts drew (`bench/layout-check.tsx --scene`). Any
  other value is a file each frame's primitives and hitboxes are appended
  to as well, under a `frame <digest>` line, for finding what differs.
  `MIRIN_METAL_TRACE_SCENE_GLYPHS=1` adds which subpixel variant each
  glyph is drawn as (the atlas tile is left out, and with it the variant):
  a trace with it differs from one without, so compare it only with
  another host given it too.
- **Driver side.** The host config logs each mutation React makes
  (`appendChild`, `insertBefore`, `removeChild`, the portal container's
  own) and each node whose props or text changed (`lib/commit-log.ts`; a
  shallow look first, so a re-render that changes only handlers or makes new
  but equal `style` objects sends nothing), and `lib/tree-sync.ts` turns the
  log into ops after the commit: a new subtree goes whole in its insert, a
  node already sent is moved, and a set goes only when the node's head (its
  JSON without children) differs from what was sent. A view whose children
  React moved more than twice in one commit is sent its new order instead
  of React's moves (React places every row between two it swaps): the log
  keeps each view's children as they were before the commit first changed
  them, the children on a longest run of that order stay (of the longest,
  the one that ends first), the ones after the last that stays go to the
  end in order (`move`/`insert` without `before`), and each other one goes
  before the child that follows it now, last to first (`lib/order.ts`). A
  swap of two rows is two moves, a row moved to the front one, a reversed
  list what React sends. Events find their
  handler on the node's current props by id, so a handler that changed
  needs nothing sent. `root.lastTree()` is the whole tree as the host now
  has it, and `root.nodeId(testID)` the last node in document order with
  that `testID`, as before.

### Focus

Which view the keyboard goes to (`src/focus/`; the rules are pure and tested
in `focus/order.rs`). A host that has it names `MIRIN_METAL_FOCUS`
(`FOCUS_MARKER`); one without refuses a tree with these props.

- `focusable` (and an `id`) on a view: Tab and Shift+Tab reach it, in
  document order together with every `input`, wrapping around; Space or
  Enter press it (`press`, with no modifiers, as the key goes down and not
  again while it repeats; GPUI's own key-up click is ignored). A press with the pointer doesn't focus
  it: GPUI's automatic focus on mouse down is off for the whole window
  (`pointer.rs` prevents it in the capture phase), fields and `onKeyDown`
  views focus themselves when pressed, and a press anywhere gives the
  keyboard back from a focused view or field to the window, as a press
  outside a web page's field blurs it: the field's `focusBorderColor` and
  caret go and it hears `focused: false`. A press in the focused field
  itself (its text, its scroll bar) leaves it there, and an `onKeyDown`
  view (a terminal's grid) keeps it. Before, a field kept the keyboard
  through any press elsewhere, so its border stayed until something else
  took it (Toasti's address field).
- `keepsFocus` on a view (with an `id`): a press inside it leaves the
  keyboard where it is, the field or view that has it keeps it, as a web
  page's `onMouseDown={(e) => e.preventDefault()}` does. A combobox's list
  (`@mirinjs/metal-ui`) sets it, so its field keeps typing while an option
  is pressed. The view and the focused field mark the press in the capture
  phase, which runs back to front, before the window's own capture
  listener reads the mark (`RootView::pointer_pressed`). A host that has
  both says `"keepsFocus":true` in its `protocol` line; an older one
  refuses a tree with the prop, so a driver sends it only to a host that
  said so.
- Hover and the keyboard: `onHover` hears only the pointer, as CSS's
  `:hover`. GPUI's default (`HoverListenerMode::InputModalityAware`) counts
  a key as the pointer leaving until it moves again, so typing in a panel
  kept while hovered (Toasti's sidebar floating out) put it away; the
  listener asks for `InputModalityIndependent`. `hoverBackground` keeps
  GPUI's look, which hides while one types.
- `focusGroup` on a view: the focusable views inside it are one Tab stop,
  entered at the one that last had the keyboard, else the one whose
  `access` says `selected` or `checked`, else the first. The arrow keys
  move between them, stopping at the ends, and Home and End go to the first
  and the last (inside the shown trap; a key that moves nothing presses
  nothing). With `selectsOnFocus` they also press the view they reach (a
  sidebar, a tab list). Fields never join a group. A host whose Home and
  End do this says `"groupEnds":true` in its `protocol` line (names
  `MIRIN_METAL_GROUP_ENDS`); in one from before they reach `onWindowKey`.
- `focusTrap` on a view: while it is in the tree, Tab stays inside it (the
  last trap in document order holds it), and a focused view outside it gives
  the keyboard back to the window. A trap appearing does too, so Enter goes
  to the sheet's own keys, not to a button behind it.
  A field that loses focus to a trap keeps its selection visible while the
  menu or sheet is open. Its caret and composition stay hidden. When the
  field becomes reachable again, it regains focus if the window still owns
  the keyboard. Another autofocus request takes precedence. Removing the
  field also cancels restoration.
- The ring: a focused view shows a ring only after the keyboard moved focus
  (CSS `:focus-visible`), and only while its window is the active one (it
  has the keyboard): another window in front hides it, and it comes back
  when this one is active again. `RING_WIDTH` 2 px wide, `RING_OFFSET` 2 px out, its
  corners the view's `cornerRadius` plus 4, drawn as an absolute child (a
  view that clips cuts it). Its color is the nearest `focusRingColor` on the
  way up (`#RRGGBB[AA]`), else a blue. Fields keep their
  `focusBorderColor` instead.
- `focusRingShown` on a view (with an `id`): it draws the same ring now, as
  if the keyboard were on it, while its window is active. It is for a
  surface that keeps its own keyboard (a grid the arrows walk in two
  directions) and says where it is, so nothing draws a ring by hand. It is
  not a Tab stop. A host that draws it names `MIRIN_METAL_FOCUS_SHOWN`.
- `focusRingGapColor` (a style, `#RRGGBB[AA]`): a band of that color,
  `GAP_WIDTH` 1.5 px, just inside the ring, for the view and the focusable
  views inside it (the nearest one set wins). Where the ring would cross
  something lit in a color it vanishes on (Dashi's accent under its purple
  ring), the band keeps it seen. A host that draws it says `focusGap` in
  its `protocol` line; an older one refuses a tree with it.
- The window's keys: when no field, `onKeyDown` view, or focusable view
  has the keyboard, the window itself does (a focus handle on the outermost
  element), so keys still arrive. Every key that reaches it and that the
  focus model doesn't use (Tab; the arrows in a group; Space and Enter on a
  focused view) goes to the last `onWindowKey` view in document order as
  `{"type":"windowkey","nodeId","key","text"?,"ctrl","alt","shift","meta",
  "repeat","pasted"?}`, where Ctrl+V carries the clipboard's text in
  `pasted`. Such a view never takes the keyboard; a new one appearing gives
  the keyboard back to the window (a driver remounts it to take the
  keyboard back from a field). A field's or an `onKeyDown` view's keys are
  its own, taken or not: a terminal keeps Tab.
- Escape is never the focus model's: in a field it is the field's
  (`{"type":"key","value":"Escape"}` to `onKey`, `onKeyPress` in
  `@mirinjs/metal`), and with a focusable view or nothing focused it goes,
  like any key the model doesn't use, to the last `onWindowKey` view, which
  inside a shown trap (a dialog) is the trap's own when it has one (the
  last in document order). The focused view keeps the keyboard; the driver
  closes the dialog (`focus::tests`).
- Focus from the driver (`src/focus/driver.rs`): `{"focus":{"id","visible"}}`
  gives a field or a `focusable` view the keyboard, and `{"blur":{"id"}}`
  gives it back to the window from `id`, when `id` has it (a blur of
  anything else does nothing). `visible` says whether the ring shows, as if
  the keyboard (`true`) or a press (`false`) had moved focus there; left
  out, it stays as whatever moved focus last. A node that takes no keyboard,
  or one behind the shown trap, is left alone (logged on stderr). The lines
  are applied after the trees and the scroll lines sent before them; while
  no window is shown the newest is kept for the next open. A host that takes
  them says `"focusCommands":true` in its `protocol` line (names
  `MIRIN_METAL_FOCUS_COMMANDS`); one from before refuses the lines on
  stderr. The screen reader's focus is the `focus` simulation, which moves
  the keyboard without touching the ring.
- A field's editing menu (since 2026-12-17): `{"edit":{"id","command"}}`,
  `command` one of `cut`, `copy`, `paste` and `selectAll`
  (`TextInputHandle.edit()`), gives field `id` the keyboard and plays the
  key that does it there (⌃X, ⌃C, ⌃V, ⌃A) once the update that asked is
  over, so the field's own code runs: a secure field never copies or cuts,
  and the driver hears the change and the selection. Not kept for a window
  that is not shown. A host that takes it says `"fieldEdits":true`; the
  driver asks only such a host (`focus/edit_tests.rs`,
  `packages/metal` `test/field-edits.test.ts`).
- A field's own menu (since 2026-12-18): a field with `onContextMenu`
  (`"onContextMenu":true` on the input) hears a right press as
  `{"type":"contextmenu","nodeId","x","y","offset"}`, `offset` the UTF-16
  offset nearest the pointer (where a click would put the caret; the caret
  and the selection stay), so a text's menu can say what is under the
  pointer (a link). The field takes the press before any `onContextMenu`
  view around it. A host that takes it says `"fieldMenus":true`; the driver
  tells only such a host, and on an older one the view around the field
  takes the press (`press/gpui_tests.rs`, `packages/metal`
  `test/field-menus.test.ts`).
- Focus events (`src/focus/report.rs`): a field or a focusable view with
  `onFocusChange` hears `{"type":"focus","nodeId","focused","visible"}`
  when it takes the keyboard (`focused`), when it lets it go (`visible`
  false), and, while it has it, when `visible` changes (a press in a field
  Tab reached: the ring would go). The one that let it go is told first.
  `visible` is the same "the keyboard moved focus last" that decides a ring
  (`:focus-visible`), whether or not the window is active. Worked out as the
  window renders, after whatever moved the keyboard, and only changes are
  sent. A host that sends them says `"focusEvents":true` (names
  `MIRIN_METAL_FOCUS_EVENTS`); one from before refuses a tree with
  `onFocusChange`. `focus::tests` drives all of this through the host's own
  view on sumi's test platform (presses inside and outside a field and a
  `keepsFocus` view, and keys while a view is hovered), and `bench/focus-check.tsx` in
  `@mirinjs/metal` (one of the gates) through a real host's simulations.
- Autofocus: fields new in a tree that ask for the keyboard (`autofocus`)
  don't race. One wins, the same every time: a field inside the shown trap
  before one behind it, then the first in document order, as in HTML
  (`Order::autofocus`, `focus/order.rs`). They used to be taken in a map's
  order, so a sheet's field and another new field asking at once left the
  caret in either.
- Typing: the host tells the driver when a text field takes the keyboard
  and when none has it any more,
  `{"type":"typing","nodeId":"root","typing":true|false}`; only changes are
  sent, a window opens not typing, and a view with `onKeyDown` (a
  terminal's grid) is not typing. An app whose menus show ❖A, ❖C, ❖Z…
  gives those keys to the field while one types (Dashi's menus channel).
  A host older than the event never sends it; no marker, no prop.
  `@mirinjs/metal`'s `NativeEvent` gains `{ type: "typing"; nodeId: "root";
  typing: boolean }` (`lib/native-events.ts` parses it and `render.ts` passes it to
  `transport.onEvent` listeners only).
- Accessibility: a focusable view is a node (a button when pressable, else
  a group) with the Focus action, and it is the tree's focus while it has
  the keyboard, so Orca follows Tab.
- `@mirinjs/metal`: `focusable`, `focusGroup`, `selectsOnFocus`,
  `focusTrap`, `keepsFocus`, `pressOnRelease`, `passRightPress`,
  `onWindowKeyDown(event: WindowKeyInfo)` on `<View>`,
  `style.focusRingColor`; `onPress` gets `{ bounds, modifiers }` and
  `onContextMenu` `{ x, y, modifiers }`, where `modifiers` is
  `{ shift, control, alt, super }` (all false from an older host).
  `focus({ visible? })` and `blur()` on a view's `ref` (`ViewHandle`) and a
  `<TextInput>`'s (`TextInputHandle`), and `focus()` and `blur()` on an
  `<Embed>`'s (`EmbedHandle`, a host that says `embedFocus`), sent only to a host that said
  `focusCommands` (elsewhere they do nothing), after the tree that has the
  node; `onFocusChange({ focused, visible })` on both, said to the host only
  when it said `focusEvents`.
- Not yet: a grid's two-dimensional arrows, rings on views in a virtualized
  list that clip them, typeahead in a group (a menu's first letter).

### Tab stops

A tab in any text moves what follows it to the next tab stop of its line, so
columns line up. Stops are counted from the line's start, every `tabSize`
times the width of the font's `0` (CSS's `ch`): 4 by default; an `input` may
set its own (`tabSize`, 1 to 64), and so may a `<Text>` (`style.tabSize`), so
a text that mirrors a field wraps as the field does. In a fixed-pitch font that is as many
spaces; in a proportional one a `0` is about twice a space, so four are wide
enough to line words up (four spaces there are about one em, which lines
nothing up). A tab always moves on: one that sits on a stop goes to the next.

The stops are set in sumi's line layout (`apply_tab_stops`,
`forks/sumi/crates/sumi/src/text_system/line_layout.rs`), after the platform shaped the
line, so every platform has the same ones and everything that reads a glyph's
place follows: the caret, the selection's wash (a selected tab is as wide as
it is drawn), a click, ↑ and ↓, the text's measured width and where it wraps.
A line breaks after a tab, as after a space.

Limits: on a line that soft-wraps, the stops of its later rows are still
counted from where the paragraph began, not from each row's start; a line set
right to left keeps the shaper's own tabs; a text cut with an ellipsis is
measured for its cut with a tab as wide as one character.

### Visibility

A window learns when no one can see it. On Wayland the compositor says so
with xdg_toplevel's `suspended` state (xdg-shell 6; mirin's GPUI fork binds
`xdg_wm_base` up to 6 and reads it, `forks/sumi/MIRIN.md`): minimized, on
a desktop that isn't shown, fully covered where the compositor tracks that.
The host sends `{"type":"visibility","nodeId":"root","visible":false}` when
it is suspended and `true` when it is seen again; only changes are sent and
a window opens seen, so a compositor that never suspends sends nothing.
Dashi's shell suspends its windows off screen (minimized, hidden, on another
Space) through its compositor's `suspend` request. An app that polls stops
meanwhile (Dashi's Activity Monitor); GPUI keeps drawing as before, which
costs nothing while the compositor sends no frame callbacks.

On macOS the same events follow AppKit's occlusion notifications. A
window that opens and minimizes immediately still sends `false` and
then `true` when focused again. This lets the driver pause polling
even if the first frame never reached the screen. See the
[macOS presentation notes](metal/engine.md#presenting-a-changed-window-on-macos).

## 2b. `@mirinjs/metal-ui`: behaviors without a look

`packages/metal-ui` gives Metal apps behaviors without a look: focus,
keys, layers, placement, selection, forms and accessibility, as unstyled
parts on UI SDK's model (vercel-labs/ui: a primitive is options, state, an
api and named parts). It takes UI SDK's design and none of its code, which
needs a DOM (its core reads `activeElement`, `MutationObserver`,
`getComputedStyle`). Public contracts are in [API design](api-design.md). See
[Building UI with @mirinjs/metal-ui](metal/metal-ui.md) for practical examples.

It replaced a 1:1 port of shadcn/ui (removed 2026-12, never published, no
copy kept). The port's example browser was the corpus of the engine's gates
and benches; they now run on `scenes`, `@mirinjs/metal`'s own (section 6,
"Validate an engine change"), and numbers measured on the browser are
labeled so in section 5b.

- **Kernel** (`src/kernel/`, `/kernel`): `definePrimitive({ name, options,
  state, sync, api }).parts({ … })` (two calls, so TypeScript knows the
  state and api before it types the parts), `createParts` (`Switch.Root`,
  `Switch.Thumb`), `createHook` (a part's props for a plain view). A part
  maps state to Metal props and `data-*` attributes; it may call hooks, draw
  no view (`element: "none"`), wrap its view (a portal), render another
  component (`as`: an input part renders `TextInput`), and track pressed,
  hovered and focused (`control`).
- **Merging** (`kernel/merge.ts`): the app's handler runs first and may
  `preventDefault()` the behavior's; `focusable`, `focusGroup`,
  `selectsOnFocus`, `focusTrap`, `occlude` and `onWindowKeyDown` stay the
  behavior's; refs compose.
- **Styling** (`src/styling/`): a part's style is the behavior's, then
  `className` (through a registered resolver, against the part's `data-*`
  attributes), then `style`; either may be a function of state. Tokens
  (`useTheme()`): `color`, `radius`, `space`, `font`, `control`, `mode`, one
  neutral light/dark default. `/tailwind` (`TailwindStyles`) registers the
  translator (`src/tailwind/lib/`: variants against attributes,
  breakpoints, grid, the v4 palette) as the resolver; `hover:bg-*` becomes
  the host-drawn `hoverBackgroundColor`.
- **Behaviors** (`src/behaviors/`, `/behaviors`): `LayerHost` (one window
  layer popups portal into, a stack so Escape closes the topmost),
  `useLayer` (Escape, outside press, `focusTrap` when modal, the keyboard
  back to the trigger), `usePosition` (flip, then clamp; drawn invisible
  until measured), `useRoving` (on `focusGroup`; typeahead through window
  keys; items by key), `usePresence`, `useAnchor`, selection with ⇧ and ❖,
  fields and forms, step keys and slider arithmetic and the undo stack
  (from Dashi).
- **Parts** (`src/parts/`): Button, Toggle, Switch, Checkbox, RadioGroup,
  Slider, Tabs, Collapsible, Select, Listbox, Combobox, Menu, ContextMenu,
  Popover, Tooltip, Dialog, Field, Form, Input, Textarea, Toast.
- **Icons** (`/icons`, `/icons/create`): lucide under its lucide-react names,
  16 px in the theme's foreground unless told otherwise.
- **Gallery** (`gallery/main.tsx`): every part, styled both ways side by side.

Rules the parts keep, from how Metal differs from a DOM: events reach Bun a
round trip late, so items are found by key and an event for one that is
gone does nothing; sizes come after layout, so a popup is placed once
measured; window keys go only to the last `onWindowKeyDown` view, so only an
open layer (or a listbox with `typeahead`) takes them; nothing animates yet,
so `usePresence` unmounts at once and keeps room for exits.

Popups stay inside the window. Open and close animations, long-list
virtualization, right-to-left mirroring and two-dimensional arrow
navigation are still missing.

Tests: `cd packages/metal-ui && bun test` mounts parts on a fake
transport (`test/harness.ts`: press with modifiers, pointer, hover, type,
field keys and submit, window keys, layout). On a real host, in check mode
in a nested compositor (`dashi-comp --backend winit --no-xwayland -c "bun
bench/parts-check.tsx <host>"`): a menu by keyboard (Space, Down past a
disabled item, Home, typeahead, Return, Escape, the keyboard back to the
trigger), a dialog keeping Tab inside, a select stepped while closed and
opened on its value, a slider's arrow, a press outside a popover.
`bench/gallery-shot.tsx <host> <dir>` saves pictures of the gallery, light
and dark, with its layers open, through the compositor's `capture`.

## 3. Process model

The app runs in Bun. It calls `spawnNativeHost(binary, options)` to start
`mirin-metal-host`, then passes the transport to `render`. Each host has
one window or shell surface at a time. A deferred host can hide and reopen
its window while keeping the latest tree and GPU context (section 6).

The host reads commands from stdin off the UI thread. The Rust driver
queues them for sumi's main-thread event loop. It applies trees and patches,
presents frames and sends input, lifecycle and protocol events back through
stdout. See [Architecture](architecture.md) and section 2 for the wire format.

The [runtime proposal](metal/spec.html) explores an in-process library,
Workers and multiple windows. The [desktop shell plan](metal/shell.html)
describes how a compositor, shell clients and services could use that model.
Both documents retain design decisions and proposed milestones. Use this
document for the host and protocol implemented today.

## 4. Platform notes

### Linux (Fedora first)

Verified 2026-10-29 on Nobara 44 (Fedora 44 base), KDE Plasma on Wayland, AMD
Radeon 890M with Mesa RADV:

- GPUI renders natively on Wayland (`WAYLAND_DISPLAY`) and falls back to X11
  when it is unset. Both paths open a window, draw the tree, and apply piped
  updates. GPUI draws its own client-side title bar on Wayland.
- Build deps (dnf): `cmake ninja-build libxkbcommon-devel libxkbcommon-x11-devel
  wayland-devel vulkan-loader-devel fontconfig-devel freetype-devel libxcb-devel
  libX11-devel`. Runtime needs a Vulkan driver (RADV, ANV, or NVK; llvmpipe works
  as a software fallback).
- `proc-macro-error2 2.0.1` triggers a future-incompat warning; harmless today.
- **Idle windows don't commit.** Stock GPUI commits a Wayland surface after
  every frame callback, drawn or not, so an unchanged window commits at the
  display's rate and an on-demand compositor never goes idle. The fork asks
  for a frame callback only when a frame draws and wakes idle windows when
  they become dirty (`forks/sumi/MIRIN.md`). Measured in dashi-comp: an
  idle desktop draws nothing.
- **Only what changed is painted.** `sumi-wgpu` compares a frame's primitives
  with the last frame's. It writes the ones that differ to the GPU, paints
  the rectangle around them (each swapchain image also where it missed
  frames) and tells the compositor that rectangle, not the whole window. A
  buffer another process draws (`embed/`) counts as changed in every frame.
  This is for Vulkan on Linux; GL paints whole frames.
  `MIRIN_METAL_WHOLE_FRAMES=1` paints whole frames, to see whether a wrong
  pixel comes from here.
- **Without a GPU the processor paints.** Where no DRM render node
  (`/dev/dri/renderD*`) has a kernel driver that a Vulkan driver draws on
  (`render_node.rs`: amdgpu, i915, xe, nouveau, nvidia-drm and the Arm ones;
  virtio_gpu only with what Venus needs; vgem, simpledrm and the like
  never), a Wayland window is painted by `sumi-wgpu`'s
  `cpu/` straight into `wl_shm` buffers, only where the frame changed and
  per buffer where it missed frames; Vulkan, lavapipe and LLVM never load.
  Every buffer is Argb8888; an opaque window's pixels start at opaque black,
  which shows what Xrgb would. smithay 0.7 (dashi-comp) keeps a surface's
  texture across buffers of one size whatever their format: a window whose
  first frame was Xrgb drew its later Argb frames without alpha, black
  where its glass should show.
  It ports `shaders.wgsl` (quads, shadows, sprites, paths, underlines),
  with row loops built for AVX2 and SSE2 and chosen at run time. A scroll
  (most quads of a content mask moved by the same whole pixels) is copied
  from the shown buffer, moved, and only what came into view or changed is
  painted (`cpu/moves.rs`; `cpu/tests/scroll.rs` holds it to painting the
  frame whole, pixel for pixel); what it asks of each primitive is hashed
  once a frame (`cpu/seen.rs`). A shadow's blur is worked out once a row
  on its straight top and bottom edges and once a column on its left and
  right, and not at all inside its caster, where the cut shows nothing
  (`cpu/shadow.rs`; `shadow_tests.rs` holds it to the pixel-by-pixel
  answer, bit for bit). In race 2's app without a GPU that took switching
  pages from 163 to 129 M instructions, the sheet from 122 to 102 M and a
  resize from 83 to 70 M. A window
  that is sent another process's dmabuf (an embed's GPU frame) moves to the
  GPU renderer, lavapipe there, once, and the log says so; an embed that
  sends mapped frames stays with the processor, and so does its text, in
  grays whatever `MIRIN_METAL_TEXT` asks.
  `MIRIN_METAL_CPU_PAINT=1` forces it and `=0` forbids it. Its pictures
  are held to lavapipe's by `cpu/tests.rs` (±2 of 255; ±3 for stretched
  glyphs and stacked translucent paths). In the race app without a GPU,
  instructions per action fell from 52 to 5.7 M typing, 194 to 21 M
  scrolling the wall and 259 to 125 M switching tabs.
- **A frame that needs nothing new goes round wgpu.** When everything it draws
  with exists already and nothing is uploaded, `sumi-wgpu` records the same
  draws straight into Vulkan (`wgpu_direct.rs`, and `DirectFrames` in
  `forks/wgpu`): one submission instead of two, no staging buffers and no
  tracking. A headless frame of 40 quads went from about 240 to 120 µs of
  CPU, and a hover in the race app from about 2.3 to 2.1 ms. New glyphs or images, a new size, a changed swapchain
  and embeds take wgpu's way; the two never overlap on the GPU.
  `MIRIN_METAL_DIRECT=0` sends every frame through wgpu, to see whether a
  wrong pixel comes from here.
- **One frame for an action and its answer.** A letter or a press changes
  the window at once, and again when the driver's patch for it arrives,
  about a millisecond later. On Wayland the first frame waits for that patch
  (`answer.rs`, sumi's `FrameWait`), 3 ms at most, and only if the driver's
  last answer came within 3 ms. Scrolls, drags and frames the compositor
  paces never wait. In the race app, from a key press to the frame with the
  driver's answer: 13.3 ms before, 2.6 ms after (medians of 40); to the first
  frame: 2.0 and 2.6 ms.

### Text on Linux

sumi's text system on Linux is cosmic-text (shaping and font fallback) and
swash (rasterising), in `forks/sumi/crates/sumi-wgpu`.

- **Variable fonts are drawn at the weight asked for.** Fedora ships Noto
  Sans CJK, Arabic, Devanagari and most of Noto as variable fonts: one face
  with a weight axis. A font id is a face at a weight: the text's own
  family gets an id for each weight asked of it, and a fallback face is
  drawn at the weight of the text it stands in for. Before 2026-11-15 a
  variable face was always drawn at its default, which for Noto Sans CJK is
  Thin (Chinese, Japanese and Korean came out hairline) and for the others
  Regular (bold Arabic was not bold). Style and width need no such care:
  cosmic-text sorts fallback faces by weight, then width, then style, and
  those are separate faces, not axes sumi sets.
- **Left as it is:** a fallback family of fixed weights that has none equal
  to the text's (Medium text over a family with Regular and Bold only) is
  passed over by cosmic-text, which then takes the nearest weight of any
  family that has the character. It was so before sumi too.
- **Text is antialiased in grays; subpixel is an opt-in chosen at spawn.**
  Grayscale is the default and the supported way. Subpixel is asked for
  when a host is started, by `MIRIN_METAL_TEXT=subpixel` in its environment
  or `spawnNativeHost(binary, { textAntialiasing: "subpixel" })`, which
  sets it, and holds for the host's life: nothing changes it while the
  host runs. A host kept warm (`deferred`) is the same process for every
  window it opens, so they all open in the mode it started with; a setting
  the person changes takes effect in hosts started after it. sumi asks for
  subpixel antialiasing on Linux (colour at a glyph's edges, sharper on a
  panel whose subpixels are the horizontal red, green, blue stripes it
  assumes). The host sets grayscale instead (`src/text_mode.rs`): it is
  what Metal drew before sumi and what Dashi's look was designed on, it is
  right on any panel, rotated or not, and a screenshot or a recording
  carries no colour fringes to another screen. `MIRIN_METAL_TEXT=subpixel`
  in the host's environment (`NativeHostOptions.env`, or the driver's own)
  asks for subpixel; a window that is not opaque (a panel over the desktop)
  draws grays either way, since the fringes need a known background (the
  next bullet but one: a surface that says it is opaque takes subpixel).
  `MIRIN_METAL_TEXT=grayscale` asks for grays on macOS and Windows, where
  the host otherwise leaves the platform's default. Layout does not depend
  on it: only glyph pixels differ. The engine reads the variable too: only
  a host that asked for subpixel has the subpixel shaders parsed while it
  starts (`sumi-wgpu`'s `wgpu_prepare.rs`); a host drawing in grays never
  uses them, and their module was 1 MB each held for as long as it lived
  (`docs/metal/engine.md`, section 7).
- **It was changeable while the host ran, for a day** (2026-11-15: a
  `{"textAntialiasing": …}` line, `setTextAntialiasing()` on the transport,
  `"textAntialiasing":true` in the `protocol` line and the marker
  `MIRIN_METAL_TEXT_ANTIALIASING`), and the owner took it out: one mode a
  process, chosen at its start, is what is supported. A driver from that
  day that still sends the line is refused as any unknown line is (logged
  on the host's stderr, `rejected line`; the host goes on in the mode it
  started with). Its transport sent the line only to a host that said the
  word, which none says now, so in practice it sends nothing. A driver
  from now against a host of that day ignores the word and has no way to
  send the line. What made the switch work is the engine's own and stays:
  it decides each glyph's antialiasing as it paints it
  (`Window::should_use_subpixel_rendering`) and keys the two kinds apart
  in its glyph atlas, which a process still needs, since an opaque window
  and a transparent surface of one host draw in different kinds. What was
  the host's went: the redraw it forced on a change, and the number in
  every retained subtree's version that made each draw anew.
- **A surface opens on the screen it names, or not at all** (2026-11-24).
  A layer or lock surface's `output` is a connector name; the host finds
  the display of that name among those it knows. A screen plugged in a
  moment ago is a `wl_output` the host binds when the compositor announces
  it, and its name arrives a round trip later. A warm spare host (Dashi
  keeps one, started before the screen came) asked at once to open the new
  screen's menu bar didn't know the name yet, opened with no screen, and the
  compositor put it on its first screen: two bars on one screen, none on
  the other. It showed with a slow compositor (a debug build) and is likely
  with a screen that wakes slowly (NVIDIA). Now the host waits for the screen
  it is asked for, up to 3 s (`src/screen.rs`), and if it never comes opens
  nothing and ends with the reason on stderr, so the driver can ask again;
  `with_role` refuses a name it doesn't know instead of dropping it.
- **A layer surface draws grays unless it says it is opaque** (2026-11-15).
  Subpixel antialiasing blends a glyph into what is behind it a channel at
  a time (red, green and blue each have their own coverage; the engine's
  pipeline uses dual-source blending and writes no alpha), so the colour
  behind has to be in the surface itself. The host opens every layer and
  lock surface transparent (`drive.rs`: its tree paints its own
  background, and the compositor blends it over the desktop), and the
  engine draws no subpixel glyph in a window whose background is not
  opaque (`Window::should_use_subpixel_rendering`). That is why Dashi's
  bar, Dock, launcher, banners and login screen are in grays beside
  subpixel windows. Forced onto a transparent surface (a host built for
  the picture, `MIRIN_METAL_TEXT=subpixel` and the engine's check off,
  over colour stripes): where the tree painted nothing, a glyph's colour
  is added to what is behind with no alpha of its own, so light text
  glows with fringes worked out against black and dark text is not there
  at all; on a translucent background the text is as see-through as the
  background. A surface that says `"opaque": true` (`surface.opaque`,
  for a layer surface and a lock surface) is opened opaque instead, as a
  window is: its text is subpixel when asked, the compositor is told the
  surface is opaque (`wl_surface.set_opaque_region`, so it need not blend
  it or draw what is under it), and its buffer has no alpha, so whatever
  the tree leaves unpainted is black and a translucent color is over
  black. It is for a bar with a solid background and a login or lock
  screen; a Dock with rounded corners, a launcher with a shadow or a
  banner are not opaque and stay in grays (subpixel there would need the
  compositor to blend per channel, which no Wayland buffer format
  carries). The engine's half is in `sumi-linux` (`wayland/window.rs`,
  `draws_decorations`): a layer or lock surface has no decorations, and
  was taken for a client-decorated window, which is always transparent.
  Default unchanged: without `opaque` a surface is what it was, pixel for
  pixel. `bench/surface-text.ts` in `@mirinjs/metal` (one of the
  gates) reads what the host drew for a window, a layer surface and an
  opaque one. A host that takes it says `"opaqueSurface":true` in its
  `protocol` line and names `MIRIN_METAL_OPAQUE_SURFACE`; one from before
  refuses a surface with `opaque` (it does not start, or refuses the
  `open`), so an app asks only a host that has it.
- **Emoji are drawn** (2026-11-15). Noto Color Emoji as Fedora ships it
  (`Noto-COLRv1.ttf`) holds COLRv1 glyphs: paint graphs of gradients,
  transforms, clips and composited layers. swash draws colour bitmaps and
  COLRv0's flat layers, not those, so every emoji was shaped and then drawn
  as nothing, on the gpui 0.2.2 build too. `sumi-wgpu`'s `color_glyph.rs`
  draws them: skrifa walks the paint graph and tiny-skia paints it (both
  were in the tree already, for cosmic-text and for SVG), into the same
  image a colour glyph from swash arrives as. A sweep gradient is drawn as
  one flat colour, the mean of its stops (tiny-skia 0.11 has none). Noto's
  emoji use none: of the 4,012 colour glyphs in Fedora's `Noto-COLRv1.ttf`
  (google-noto-color-emoji-fonts 20260921) not one reaches a
  `PaintSweepGradient`, counted with fontTools over every glyph's paint
  graph, so the flat colour is only ever another font's. A font
  is taken for an emoji font by its PostScript name, `NotoColorEmoji`, as
  upstream does: another colour font (Twemoji) is still drawn as plain
  outlines or not at all.
- **An emoji is drawn as an emoji** (2026-11-17). cosmic-text's fallback
  on Linux lists Noto Sans Symbols before Noto Color Emoji, so a character
  both have came out as a black outline among coloured neighbours: U+1F610
  😐 and a few dozen faces and signs. `sumi-wgpu`'s `emoji.rs` reads each
  grapheme's presentation: `Emoji_Presentation=Yes` without U+FE0E, or any
  emoji with U+FE0F, is shaped with the colour font first (the family of
  the face named `NotoColorEmoji`, else the first installed of Noto Color
  Emoji, Twemoji, Apple Color Emoji, Segoe UI Emoji, JoyPixels); an emoji
  with U+FE0E is shaped with the first text face that has it (cosmic-text's
  own last resort sorts emoji faces first), looked for once per character.
- Tests: `crates/mirin-metal/tests/text_weight.rs` and `tests/emoji.rs`,
  with small fonts cut from Noto Sans, Noto Sans Symbols and Noto Color
  Emoji (`tests/fonts/`).

### Unified title bar (Dashi, macOS and Windows)

Apps such as macOS Notes put their own toolbar in the title bar: the sidebar and
toolbar run to the top edge and the window controls float over the content.
Metal does this on Dashi's compositor through a Dashi-private protocol,
`dashi-chrome-v1` (`dashi_chrome_manager_v1.get_chrome(toplevel)` makes a
`dashi_chrome_v1`; `set_style(standard | unified)`; the event
`controls(x, y, width, height)`). The XML lives in Dashi
(`protocols/dashi-chrome-v1.xml`, with its `PROTOCOL.md`) and is copied into
sumi-linux (`forks/sumi/crates/sumi-linux/protocols/`) and dashi-comp; version 2
adds glass ("Glass (Dashi)" below), version 4 hides the controls and version 6
places them (below).

- **Ask for it.** `spawnNativeHost(binary, { titleBar: "unified" })`, or
  `MIRIN_METAL_TITLEBAR=unified`. The value is `standard` (default) or
  `unified`; anything else makes the host exit with status 2. In the host it
  becomes `TitlebarOptions::appears_transparent`, and the Wayland client binds
  the manager when it is advertised and sets the style before the window's
  first commit (`forks/sumi/MIRIN.md`). Windows still ask for server-side
  decorations, which Dashi needs to honor the style.
- **What the compositor does.** No title bar and no title text; the surface
  starts at the top of the frame. Dashi still draws the rounded corners, the
  shadow, and the traffic lights at their usual spot, now over the surface; a
  press on a light goes to the compositor, everything else to the app. The
  app moves the window with `xdg_toplevel.move` and zooms it with
  `set_maximized` / `unset_maximized`.
- **The controls area.** The app keeps the `controls` rectangle empty. Dashi
  includes the margins. On macOS the host measures AppKit's button frames in
  logical points from the top left of the content view, without margins.
  The host sends it as a
  `chrome` event, `{"type":"chrome","nodeId":"root","titleBar":"unified",
  "controls":{"x":0,"y":0,"width":80,"height":28}}`, when the window opens and
  on every change; `useWindowChrome()` returns `{ titleBar, controls }` and
  re-renders on it.
- **Drag regions.** A press on a `<View dragRegion>` starts a window move.
  Only the innermost eligible region handles each press. Buttons, pointer
  handlers and text fields keep their clicks. On macOS, unified windows
  handle their own title-bar gestures, including along the top edge.
  Double-clicking a drag region follows the macOS title-bar setting
  (zoom, fill, minimize or do nothing). Other platforms use window zoom.
- **Windows.** A unified window keeps Win32's resize frame. Metal draws
  minimize, maximize or restore, and close over the toolbar and gives sumi
  their native non-client hit areas. Hovering over maximize can open Snap
  Layouts. The movable area is 99 × 48 logical pixels with 14 pixels before
  the buttons and 10 after them. It starts at the top left. The host reports
  its position through `chrome` and honors both visibility and placement
  requests. When the cursor leaves the window, a `pointerHover` view
  receives its final position in window coordinates, even when it left
  directly from a caption button. Moving between the toolbar and a button
  keeps the pointer in the window. A drag region starts a system move. A double click and
  `desktop.toggleZoom()` switch between maximized and restored bounds.
- **Fallback.** On a compositor without the protocol (KDE, GNOME) the window
  keeps the standard server-side title bar, `titleBar` reports `"standard"`,
  and `controls` is `null`. The same holds if Dashi does not honor the style
  (the app asked for client-side decorations): the effective style is only
  `unified` while the compositor reports a controls area. Apps should render
  the same toolbar either way, padding by `controls` when it exists.
- **First frame.** The hook starts at `standard / null` until the first
  `chrome` event, which arrives at startup; an app that pads by `controls`
  re-lays out once.
- **Hiding the controls.** An app whose sidebar holds the controls in its top
  row hides them while the sidebar is hidden: `useHideWindowControls(hidden)`.
  While any mounted component passes `true` the controls are hidden; they show
  again once none does. The driver sends the host `{"windowControls": false}`
  (then `true`), only to a host whose `protocol` line says
  `"windowControls": true` (an older host refuses the line). The host calls
  sumi's `Window::set_window_controls_visible`: on Dashi it sends
  `dashi_chrome_v1.set_controls_visible` when the chrome object is version 4
  or later (the manager is bound up to 4), and the compositor fades the
  lights out (about 140 ms) and gives presses there to the window; an older
  Dashi keeps showing them, with no error. On macOS the native title bar's
  traffic lights are hidden, only on a window whose title bar appears
  transparent (`titleBar: "unified"`). A standard title bar stays whole. `controls` keeps reporting their area while they are
  hidden, so an app can lay out for their return. A resident host keeps the
  word across `hide()` and `open()`.
- **Placing the controls.** An app whose sidebar holds the controls in its
  first row, on the right or floating in from an inset, moves them with it:
  `useWindowControlsOrigin({ x, y })` puts the top-left of their area at that
  point of the window (`null`: back where the platform puts them); while
  several mounted components place them, the last with a word wins. The
  driver sends the host `{"windowControlsOrigin": {"x": 556, "y": 0}}` (or
  `null`), only to a host whose `protocol` line says
  `"windowControlsOrigin": true`. The host calls sumi's
  `Window::set_window_controls_origin`: on Dashi it sends
  `dashi_chrome_v1.set_controls_origin` when the chrome object is version 6
  or later (the manager is bound up to 6); the compositor draws the lights
  and takes their presses there at once (not on the next commit) and reports
  `controls` at the new place. Then the `chrome` event carries
  `"movable": true` and `useWindowChrome().movable` is true, so an app lays
  out for lights it places. On macOS a unified window reports `movable`
  when the host can measure the native buttons. The host uses sumi's
  `set_traffic_light_position`, keeping the row and its symmetric vertical
  padding inside the window. Passing `null` restores the original AppKit
  position. A resident host keeps the place across `hide()` and `open()`.

### Glass (macOS)

A root `View` with `material="veil"` uses AppKit's native Liquid Glass
(`NSGlassEffectView`) on macOS 26 or later. The host places the effect
behind the Metal content on the UI thread and sizes it with the window.
On older macOS versions, or for other root materials, sumi uses
`WindowBackgroundAppearance::Blurred` with an `NSVisualEffectView` in
behind-window blending mode.

Opaque children shield page content and nested material views keep their
fallback fills. Neither effect blurs content inside the window. Switching
between two active effects preserves the current `drawing` state.

AppKit controls the blur radius. The root's `backgroundColor` supplies a
tint at 20, 35, 55, 75 or 90 percent of its alpha for `veil`, `thin`,
`regular`, `thick` or `paper`. With `materialTint={false}`, the root fill
is absent while drawing glass, so the app can paint its own tint. The
`glass` event reports `drawing`, `untinted: true` and a null tone on
transitions. Removing the material restores an opaque window. When macOS
Reduce Transparency is enabled, the next render uses the normal solid fill.

### Glass (Dashi)

A view with `material` is a pane of glass: the compositor fills it with that
material (what is behind the window, blurred, saturated and tinted, as Dashi's
shell sets each material's look), rounded at the view's `cornerRadius`
(`crates/mirin-metal/src/glass.rs`). The five names are Dashi's Frost
materials: `thin` (the bar, the Dock), `regular` (menus, Control Center, the
launcher, banners, sheets), `thick` (the focused window's sidebar), `paper`
(widgets) and `veil` (the lock screen's band).

- **With its frame.** The view paints its pane while the frame paints
  (`Window::paint_glass`, sumi's `glass.rs`): its bounds as laid out in that
  frame, clipped by what clips it (`clip`, a scroll view), a scroll view's own
  box rather than its content's, its border included. The panes ride in the
  frame's `Scene` (`Scene::glass`, back to front), and the Wayland window sends
  them just before it presents that scene (sumi-linux
  `wayland/glass.rs`): the blur region on `ext-background-effect-v1` (the
  union of the panes, each corner cut in one-pixel steps as the whole-window
  blur does) and `dashi_glass_v1` (`clear`, or one `add_pane` per pane with
  its exact radius and level), so the commit that shows the frame carries
  both. A pane something clips (a list scrolled past it) keeps its whole
  shape (`GlassPane.shape`) beside what shows (`bounds`): with version 3 it is
  sent whole and `cut_pane` to what shows, so the compositor cuts it straight
  there with its own corners; before, the part that shows went as a pane of
  its own and was rounded again at the cut (Dashi's widget column read as
  squashed cards). An older Dashi still gets the part that shows. A panel that
  grows never shows glass a frame behind it, which a rect sent from
  `onLayout` over the shell's IPC did (the blur spike). Nothing is sent while
  the panes stay the same.
- **The protocol.** `dashi-chrome-v1` version 2 (`get_glass(surface)`, any
  surface: a layer surface, a popup, a lock surface, a toplevel). Dashi owns
  its XML (dashi-comp's `crates/dashi-comp/protocols/dashi-chrome-v1.xml`,
  with a `PROTOCOL.md` beside it); `forks/sumi/crates/sumi-linux/protocols/`
  holds a byte-for-byte copy. At most 16 panes a commit (the host keeps the
  backmost 16) and a radius of at most 512. Panes go back to front: a later
  one is drawn over an earlier one. Version 3 adds `cut_pane` (above). Its
  `tone` reaches the app (below). Version 5 adds `untint_pane` (below), and
  version 6 places a unified window's lights; the manager is bound up to 6.
- **Keeping to the protocol.** A broken rule is a protocol error, and the
  compositor ends the connection: the window is gone. The Wayland window
  keeps the rules on its side (`glass.rs`, `PaneSender`): a `cut_pane` or
  `untint_pane` goes only right after the `add_pane` of its own pane, at
  most 16 panes go between two commits, and a list sent with a frame whose
  present failed (never committed) is not added to; the object is made
  again instead. It never sends `clear`: Dashi's version 5 put
  `untint_pane` at opcode 3 and `clear` at 4, version 6 put them back (so
  every message keeps the opcode 0.10.0 shipped, Dashi's D1610), and a
  `clear` sent to a version 5 Dashi reads as an `untint_pane` with no pane,
  `no_pane` (Toasti's window closed when its sidebar hid, 2026-12-11).
  Glass that goes is the object destroyed (opcode 0 in every version), and
  glass that comes back is a new object. `untint_pane` goes at opcode 3 to
  a version 5 manager and at 4 from version 6. When the connection breaks
  all the same (any protocol error, or the compositor gone), the app's
  event loop ends and the host exits with status 3, the error said once
  (`platform.rs`; before, it spun on the closed socket, writing the same
  line millions of times). The host's logger writes a line said again and
  again once, then how often it came (`trace.rs`).
- **Untinted, for an app that tints itself.** A view with `materialTint:
  false` asks for its material without the compositor's tint or contrast
  floor: the level's blur, colour lift, grain, rim and keel only. Its
  children lay the whole tint (Toasti's sidebar: white or graphite frost,
  or a colour, at the person's opacity) and keep their own words' contrast.
  The pane carries `GlassPane.tinted` (false, `Window::paint_glass`'s last
  argument), and the Wayland window sends `untint_pane` after its
  `add_pane` only when the glass object is version 5 or later; an older
  Dashi tints the pane as before, with no error. The host says it takes the
  prop (`"materialTint":true` in its `protocol` line; an older one refuses a
  tree with it), and the `glass` event says whether the compositor leaves
  the tint out (`untinted`, `Window::glass_untints`: the manager is version
  5), which `useWindowGlass().untinted` gives the app: with it the app's
  tint is the whole tint; without, its tint lies over Dashi's. Where glass
  is solid (Reduce Transparency) the pane is the level's solid twin either
  way. Only `false` is sent, and only on a view with a `material`.
- **When there is none.** Panes are sent while the compositor offers
  `dashi_chrome_manager_v1` version 2 and `ext_background_effect_manager_v1`
  with its `blur` capability. The view leaves its `background` out
  (`Window::is_glass_available`) once the surface's `dashi_glass_v1` says
  `drawing(material)`: the compositor tints, or draws the material's solid
  twin itself (Reduce Transparency). Until then (the first frame with a
  pane makes the object), and when it says `none` (the person turned glass
  off for the app), and wherever there is no protocol (KDE, GNOME, an older
  Dashi), the view paints its `background` as before: give it the
  material's solid twin. Without the protocols nothing is bound or sent.
  When the capability or `drawing` changes, the window is drawn again. Without the `dashi` cargo feature there is never glass. A
  window that asked for sumi's whole-window blur
  (`WindowBackgroundAppearance::Blurred`) keeps it, and its panes are not sent.
- **What the app hears.** `useWindowGlass()` gives `{ available, drawing,
  tone, untinted }` (`untinted`: above): whether the host takes `material` (its `protocol` line says
  `glass`), whether the compositor draws the panes now (`dashi_glass_v1`'s
  `drawing`), and the colour behind the first pane (`tone`, `#rrggbb`,
  blurred and lifted, before the tint), so words on the glass can lean to
  it; the host sends a `glass` event when either changes (`observe_glass`
  in sumi's window). `useWindowActive()` says whether the window is the
  active one (an `active` event on each change; true until the host says),
  and `useHostProtocol()` the host's `protocol` line, so a view sends a prop
  only to a host that draws it. A host that sends them says `focusGap`.
- **The scale.** `useWindowScale()` gives the window's scale factor, device
  pixels per point (1, 1.75, 2…), or null until the host says (an older host
  never does). The host sends a `scale` event (`scale: number`) with the
  window's first frame and whenever `Window::scale_factor` changes (the
  window moved to a screen of another scale, or the screen's changed); it
  compares at each frame, which a scale change always brings. An image is a
  picture scaled by the GPU, so a view that must draw a line one device
  pixel wide at any scale (a hairline baked into an SVG) sizes it from this.
- **Light or dark.** `useWindowAppearance()` gives `"light"`, `"dark"`, or
  null until the host says (an older host never does; the app picks its
  own default). The host sends an `appearance` event (`appearance:
  "light" | "dark"`) as the window opens and on each change, from sumi's
  `Window::appearance` and `observe_window_appearance`: on Linux the
  desktop's colour scheme through xdg-desktop-portal's Settings
  (`org.freedesktop.appearance` `color-scheme`; no preference reads as
  light), on macOS the window's `NSAppearance`, on Windows the system's app
  mode. Vibrant appearances count as their plain twin. On Linux the window
  opens before the portal answers and says light meanwhile, so the first
  word waits for that guess to change, or 300 ms (`appearance.rs`): a dark
  desktop is never told light first.
- **In a window.** An app's window is opaque, but while a frame of it has
  panes its surface takes alpha (premultiplied, as Wayland composites it;
  `Inherit` counts as premultiplied) and promises no opaque region, so
  glass under a view with no fill shows; the window goes opaque again
  with its next resize once the panes are gone. A configure while it has
  panes (a focus change, a resize) keeps the promise off too
  (`promises_opaque`): before, a window whose panes were there from its
  first frames (a sidebar) was drawn black where its glass should show. The blur capability is
  read from its bits: wayland-protocols 0.32.9's XML says `blur` is 0, the
  protocol and Dashi send 1.
- **Shadows.** A view's drop shadow is cut out of the view itself
  (`Shadow::caster_bounds`, its corners in `corner_radii`), as CSS clips an
  outer `box-shadow` to outside the border box: a material view paints no
  fill while the compositor draws its glass, and its shadow never darkens
  the glass from inside.
- **Kept drawings.** A material view is never part of a retained subtree
  (`retain.rs` `pure_view`): a kept drawing would paint no pane. A view that
  virtualizes its rows cannot be glass; put the list inside one.
- **Protocol line.** A host that takes `material` says `"glass":true` (names
  `MIRIN_METAL_GLASS`); one from before refuses a tree with it, so a driver
  sends it only to a host that said so. `@mirinjs/metal`: `<View material="regular">`.
- **Tests.** `glass::tests` (panes as laid out, a resize's first frame, back to
  front, clipped, the border, the fill only while there is no glass, kept
  subtrees, and the scene the platform presents) and sumi-linux's
  `wayland::glass::tests` (whole pixels, clipping, the radius clamp, the
  materials' numbers, the packed array, the region).

### File transfers

See [file transfers](metal/file-transfers.md) for multi-file drops on macOS,
Windows, Wayland and X11, and copy-only dragging from macOS, Windows and
Wayland. The details below describe the Wayland implementation.

- **Out.** `<View dragFiles={{ paths, icon?, iconSize? }}>`: a left press there
  and a move of 6 pixels with the button held starts a Wayland drag
  (`wl_data_device.start_drag`, GPUI's `Window::start_file_drag`, added in
  the vendored copy). It offers `text/uri-list` for copying, which is what
  GTK and Chromium read files from, and the paths as text, one a line
  (`text/plain;charset=utf-8`, `UTF8_STRING`, `text/plain`), as a GTK file
  drag does, for a terminal or a text field that takes no file list; `icon` (PNG,
  JPEG, or SVG) is drawn into a shm buffer, `iconSize` logical pixels across
  (48 by default) at the window's scale, centered under the pointer. A
  click without moving is still a press. `paths` are read when the drag
  starts, so a view can pass the selection it belongs to.
- **In.** `<View onDrop={(event) => …}>`: files dragged over the window, from
  any app (this one too), reach the deepest painted `onDrop` view under the
  pointer, inside every scrolling or clipping ancestor (`drag.rs`):
  `enter`, `over` while moving, `leave`, or `drop`, with window coordinates,
  the paths, and the keyboard's modifiers. Only file lists are accepted
  (GPUI's external paths); text drags are not. The window accepts a drag
  as it enters, with that drag's serial, when it offers `text/uri-list`
  (`wl_data_offer.accept`, then `set_actions` copy, then `receive`), and
  refuses one with no file in it, a link or text, as GTK refuses a drag
  (`set_actions(0, 0)`, `accept(serial, nil)`), keeping the offer until
  the drag leaves: the source then hears `wl_data_source.cancelled` at the
  drop. Before 2026-11-15 it accepted at every offer that named the type,
  with the serial of the drag before, and destroyed an offer it had
  accepted when the list held no file: the compositor told the source the
  drop was performed and nothing after, and a GTK source's drag never
  ended.
- **Not yet.** Other platforms (GPUI's default is to refuse the drag), a
  drag of anything but files (a link dropped on a Metal window is refused,
  and a Metal view cannot drag one), choosing move over copy in another
  app (the drag offers copy only; an app moving files within itself decides
  on its own), and the file-transfer portal's
  `application/vnd.portal.filetransfer`: a sandboxed app (a Flatpak without
  the files' directory) gets a `file://` URL it may not be able to open.
- **Checked against other apps (2026-11-15).** Real drags in a nested
  `dashi-comp`, each side's `WAYLAND_DEBUG=1` kept: a file from a Metal
  view dropped on a GTK 4.22 `GtkDropTarget` for `GdkFileList` arrives as
  the file, on one for text as its path, and on Helium's (Chromium, on
  Wayland) `<input type="file">` is chosen by the field (`drop`, then
  `change`, with the file's name and size); Chromium and GTK both ask for
  `text/uri-list` and nothing else. A GTK file drag (which offers
  `text/uri-list`, text and the portal's two types) dropped on a Metal
  `onDrop` view gives `enter`, `over` and `drop` with the path. A link
  dragged from GTK (`text/uri-list` with an `https:` URL, text,
  `text/x-moz-url`, what Firefox offers) is refused and its source ends
  with `cancelled`. Helium started as an X11 app (`--ozone-platform=x11`,
  under the compositor's Xwayland) gets nothing from the same Metal drag:
  the page hears no `dragenter` and the source hears `cancelled`. That
  path is the compositor's, between Wayland and X11.

### Accessibility on macOS and Windows

The window uses sumi's native AccessKit adapter for NSAccessibility and
UI Automation. When assistive technology connects, the renderer builds
the full accessible view tree each frame. It uses the same role, state,
text run and action logic as the Linux publisher. Password fields expose
only bullets. A platform request for a press, edit or focus change goes
through the current window's input handlers. Set `MIRIN_METAL_ACCESSIBLE=0`
to turn off the adapter. AT-SPI-specific relationships and incremental
updates described below apply to Linux.

### Accessibility on Linux (AT-SPI)

- **The tree.** Each Linux window publishes an accessibility tree over AT-SPI
  through AccessKit's Unix adapter (`src/access/`), so Orca reads Metal's UI.
  It is made from the element tree and what only the renderer knows: painted
  bounds, which field has the keyboard, and what is typed in it (the buffer,
  not the driver's lagging value; never a password field's), and brought in
  line after each paint in which the element tree, painted bounds, the
  focus, the typed text, its caret or selection, or the window's focus
  changed.
- **What it costs.** Nothing while the session has accessibility off, next
  to nothing while it is on and nothing has read the application, and what
  changed once something has.
  - *Who listens.* AccessKit's adapter joins the accessibility bus when
    `org.a11y.Status.IsEnabled` is true on the session bus (GNOME's
    `toolkit-accessibility` setting; a screen reader turns it on, and it
    stays on) and asks the window for its tree then. Until it asks, and
    after the setting goes off, the host builds nothing and keeps nothing
    (it used to build the whole tree on every update either way). Asked,
    the adapter is told there is no tree yet and the window is woken to
    publish one at once, painted or not (the tree lives on the window's
    thread; a window out of sight paints no frame).
  - *Who reads.* Accessibility stays on for a whole session once anything
    turns it on (the Dashi shell does, for its agents), so being on the bus
    says nothing of a reader. Until something reads the application a window
    publishes a stub (`access/stub.rs`): itself and the element with the
    keyboard, under the ids the whole tree gives them, so a program that
    follows only the focus hears it move. The application is read once
    anything calls one of its nodes (or its own object's methods), or
    registers for more than the focus and window events, as Orca does. The
    call that finds it unread waits until every window has handed over its
    whole tree and all of it is on the bus, then is answered from that:
    no reader ever sees the stub. From then on the application costs what
    changed, until accessibility is turned off. The gate is in mirin's fork
    of the adapter (`forks/accesskit_unix/src/readers.rs`); with
    `MIRIN_METAL_ACCESSIBLE=all` whole trees go out from the start, as
    before. `bench/a11y/unread.tsx` checks it over the bus.
  - *What an update carries.* The host keeps the tree as the adapter has it
    (`access/published.rs`) and hands over only nodes that differ from it.
    A view's subtree is remembered by `Document::subtree_generation`, so a
    patch has only the views it reached made again (`access/walk.rs`), the
    views on the way down to them included; a whole tree makes every node
    again and still sends only the ones that differ. What is typed in the
    focused field and the option a focused combo box points at are laid
    over that one node, so typing and moving the focus rebuild nothing.
    Nodes that left the tree are never named: AccessKit drops what is no
    longer under the root.
  - *Bounds.* They follow the paint, not the tree (a scroll, a resize, a
    row that grew above), and what moves as one is one node. The layout
    map (`src/layout.rs`) keeps each painted node by where it sits in what
    draws it, a *group*: a retained subtree, or a scroll view's content
    (its top left is recorded by a zero-size first child, before anything
    in it); a group is kept by where it sits in the group around it. A
    scroll, or a push from above, changes one group's place and no node's.
    In the tree a view that is such a group, with a node under it that has
    bounds, is a *frame* (`access/place.rs`): its node carries a transform
    (the group's place), and the bounds under it are from its top left.
    A view that is only layout gets a node for the frame alone, a generic
    container, which AccessKit's adapters leave out of what they publish:
    its children are the node above's to a screen reader, as before.
    AccessKit adds the transforms up when a client asks where a node is
    (`Component.GetExtents`, a hit test), so the answer is current at once,
    with nothing held back to settle. When a frame ends the layout map
    names exactly the nodes and groups whose place changed, came or went
    (`layout::Changes`): only those are looked at, and a frame in which
    nothing moved looks at none. A node whose frame and group disagree (a
    frame not painted yet, a tree newer than the paint) is placed by where
    things are in the window and looked at again whenever anything moved.
    A virtualized list's rows are its content's group too: GPUI's list
    says where it paints its content before it prepaints a row
    (`List::on_content_origin` in the fork), so its scroll is one frame's
    transform, as a scroll view's is. A scroll view's own children have
    bounds (GPUI handed a view with a tracked scroll handle none, so they
    were in no layout answer and a screen reader heard no extents for
    them).
  - *Signals.* A frame's move tells the bus nothing: no node a client
    sees changed its own bounds. Nodes that move on their own (a reflow)
    each change, and AccessKit sends `object:bounds-changed` for each;
    mirin's fork of the adapter sends it only while something on the bus
    registered for it (`forks/accesskit_unix/MIRIN.md`), as at-spi2-atk
    does: it asks the registry when it joins the bus and again while
    bounds change, at most once a second, so a client that registers
    later hears them within a second. Orca registers for no bounds changes (its listeners:
    `src/orca/script.py`), nor does the Dashi shell.
  - *The adapter's thread.* AccessKit takes an update on the window's
    thread and queues what it tells the bus; its own thread (named
    `accesskit`) turns that into D-Bus calls and signals. An update that
    adds nodes sends an `AddAccessible` for each, with the node's place
    among its parent's children. Upstream counted the siblings before the
    node for each one, so n children added under one parent (a view
    switched, a list replaced) cost the thread O(n²); mirin's fork of
    AccessKit's AT-SPI layer (`forks/accesskit_atspi_common/MIRIN.md`)
    lists a parent's children once for each state of the tree and looks
    the places up. A node with many children that changes (a window
    resized whose list is among its children) no longer compares its
    lists child by child on the window's thread either, and AccessKit's
    two states of the tree (as last reported, and as the next update
    makes it) share each node's data (`forks/accesskit_consumer/MIRIN.md`).
  - *Checking it.* `access/tests/` drives runs of patches, focus, typing,
    scrolls, pushes and subtrees kept or no longer, recording each frame in
    the layout map as the renderer does, and hands every update to
    AccessKit's own tree (`accesskit_consumer`, which refuses an update it
    cannot place): after each, what a screen reader has is what a tree
    made from nothing gives, every node is found where it was painted
    (AccessKit's `bounding_box`, the adapter's way), and the tree as a
    screen reader walks it is the one without frames. `layout/tests.rs`
    runs random frames against the layout map as it was before
    (`layout/tests/old.rs`): the same nodes painted at the same places, and
    the changes named are exactly the places that changed.
    `MIRIN_METAL_ACCESS_CHECK=1` makes both comparisons in a running host
    after every update and reports a difference on stderr.
    `bench/a11y/extents.tsx` reads an app's whole AT-SPI tree over the bus
    after each of a series of scrolls and changes, the moment the frame is
    painted, for comparing two hosts.
  - *Trace.* `access: built N nodes, published M in X ms (P placed again;
    the adapter took Y ms, S signals)` after each update: nodes made again
    from their elements, nodes handed over, the time on the window's
    thread, the kept nodes the layout said moved, and the AT-SPI signals
    the update queued for the bus (`bench/stress.tsx` and
    `bench/native.tsx` read it).
- **What it says.** A view with `access` (`accessibilityRole`,
  `accessibilityLabel`, `accessibilityState`, `accessibilityLiveRegion` in
  `@mirinjs/metal`, React Native's names) is a node with that role, name and
  state; a view with `onPress` and no role is a button named by its text; a
  text is a label; a field is a text input (a password input when secure)
  named by its placeholder, or an editable combo box when its role says
  `combobox`. Views that say nothing are only layout: their children join
  the node above. A labelled option, button, status… stands for its text,
  which isn't read twice. A focused combo box points at the selected option
  as its active descendant, so the selection is announced as it moves while
  the keyboard stays in the field; a live region is announced when it
  changes. A view with an expanded state is expandable and expanded or
  collapsed (AT-SPI `EXPANDABLE`, `EXPANDED`, `COLLAPSED`), and when it can
  be pressed it takes `expand` or `collapse`, which press it; a `dialog` is
  modal. Node ids are hashes of the elements' ids, stable across trees.
- **Roles, states and values** (`access/roles.rs`). Besides the roles above,
  `radio`, `radiogroup`, `slider`, `progressbar`, `tabpanel`, `separator`
  (AccessKit's splitter, AT-SPI `SEPARATOR`), `tooltip`, `toolbar`,
  `menubar`, `menuitemcheckbox`, `menuitemradio`, `spinbutton`, `tree` and
  `treeitem`; a radio's, a slider's, a progress bar's, a tooltip's and a
  checkable menu item's label stands for its content, as a button's does.
  `access` takes `checked` and `pressed` as `true`, `false` or `"mixed"`
  (AccessKit's toggled: a button with `pressed` is a toggle button, AT-SPI
  `TOGGLE_BUTTON` and `PRESSED`; mixed is `INDETERMINATE`), `invalid`
  (`INVALID_ENTRY`, through mirin's fork of the AT-SPI layer), `required`,
  `readonly`, `multiselectable`, `orientation` (`horizontal` or
  `vertical`), and `value`: `{"min","max","now","text"}`, React Native's
  `accessibilityValue`, the AT-SPI `Value` interface (`CurrentValue`,
  `MinimumValue`, `MaximumValue`) with `text` as the words read; a number
  that is not finite is left out. A view with `onAccessAction` takes the
  `increment` and `decrement` actions (named so by mirin's fork of the
  AT-SPI layer, `forks/accesskit_atspi_common/MIRIN.md`), and AT-SPI's
  `SetCurrentValue` is one step toward the value asked; each reaches the
  driver as `{"type":"accessaction","nodeId","value"}`, and the driver moves
  the value (it owns it). Parsed strictly: an unknown field, a `checked` of
  any other word, an `orientation` of any other is refused.
- **Relations** (`access/relations.rs`). `labelledBy`, `describedBy` and
  `controls` name other nodes by their `nativeId` (a view's, a text's or a
  field's; React Native's `nativeID`). A view with a `nativeId` and nothing
  else to say is a node a screen reader never sees by itself (a generic
  container, as a frame's), so it can be named. They are resolved against
  the tree as published, as each update ends: a name no node has is left
  out (AccessKit's consumer unwraps every relation it follows, so one that
  led nowhere would bring the adapter down), and when a node named comes,
  goes or says other words, the nodes that name it go in the same update.
  `labelledBy` is AccessKit's `labelled_by`, and the named nodes' words
  (a label, a text's words, else the texts under it) are the node's label
  when it has none; `describedBy`'s words are its description (AT-SPI
  `Description`; AccessKit's `described_by` reaches no Linux screen reader);
  `controls` is AT-SPI's `CONTROLLER_FOR`. A node named by others is not
  reported nameless (`MIRIN_METAL_ACCESS_CHECK`).
- A host that takes all of these says `"accessRoles":true` in its
  `protocol` line (names `MIRIN_METAL_ACCESS_ROLES`); one from before
  refuses a tree with any of them (an unknown role was always taken: a
  node with no role of its own). `@mirinjs/metal`: the new
  `accessibilityRole`s, `accessibilityState`'s `checked: "mixed"`,
  `pressed`, `invalid`, `required`, `readonly`, `multiselectable` and
  `orientation`, `accessibilityValue`, `accessibilityLabelledBy`,
  `accessibilityDescribedBy` and `accessibilityControls` (a name or a
  list), `nativeID` on a view, a text and a field, and
  `onAccessibilityAction({ action })` on a view (said to the host only when
  it said `accessRoles`). Checked against AccessKit's own tree in
  `access/tests/roles.rs`, through the AT-SPI layer's actions and states in
  its fork's tests, and over the bus by an AT-SPI client (Atspi, as Orca
  reads it): `bench/a11y/roles.tsx` in `@mirinjs/metal`, under
  `bench/a11y/run.sh on` (a private session and accessibility bus) in a
  nested compositor, reads each role, name, description, state, value and
  range, action and `CONTROLLER_FOR`, then calls `increment`,
  `SetCurrentValue` and a disclosure's `expand` and checks the app heard
  each. Until 2026-12-03 the host passed on only a press, a focus and a
  field's edits from AccessKit (`access/linux.rs`), so a disclosure's
  `expand` and `collapse` reached AT-SPI and did nothing; they press it now.
- **A field's text.** Every field publishes its text as AccessKit text runs
  (`access/text.rs`), so AT-SPI gives it `Text` and `EditableText`: an agent,
  Orca or dictation reads its words (`GetText`), the caret
  (`CaretOffset`), the selection (`GetSelection`) and the length
  (`CharacterCount`), and hears `text-changed` and `text-caret-moved`. One
  run a line, ending with its line break (a line past 255 characters goes on
  in runs on the same line: a run's word starts are bytes); a character is a
  Unicode scalar value, as the field's caret moves; a word starts at a
  non-space after a space. The field with the keyboard reads what is typed,
  with its caret and selection; another reads the driver's value and has no
  caret. A password field publishes a bullet a character: whether it is
  filled, and how much, never what. Only the runs that changed are handed
  over. Runs have no bounds of their own yet (no caret rectangle).
- **Actions.** A screen reader's press is a simulated click on that element
  (`sim.rs`), the same path the person's click takes. Its focus gives a
  field or `focusable` view the keyboard (`{"kind":"focus"}`) and never
  presses it. A field's text is set as typing it would be (`edit.rs`: the
  same cleaning, `onChangeText` fired, then the selection reported), the
  keyboard staying where it is: `SetTextContents` (AccessKit's `SetValue`)
  replaces it whole, `InsertText` and `DeleteText` select the range and
  replace it (`ReplaceSelectedText`; answered by mirin's AccessKit forks,
  upstream's says not supported), and `SetCaretOffset` / `SetSelection`
  move the caret and the selection (`SetTextSelection`).
- **The application.** The AT-SPI application is named by the driver
  (`MIRIN_METAL_APP_NAME`, `appName` on `spawnNativeHost`), else by the
  first window's title, never the host binary's file name (AccessKit's
  default, which made Orca call every app "mirin-metal-host"). The first
  window of a host names it for the host's life. The name is set through
  mirin's fork of AccessKit's Unix adapter (`forks/accesskit_unix/MIRIN.md`).
- **Windows shown and gone.** A window that has the keyboard when its tree
  first reaches the bus announces itself: `window:activate`, then the
  focused node, so Orca reads a resident launcher's field each time it is
  shown (AccessKit sent only the focus, from a window Orca never saw
  activate, and Orca ignored it). A window that closes or is hidden sends
  `window:deactivate` first.
- **Drivers.** The host binary names `MIRIN_METAL_ACCESSIBLE`
  (`ACCESSIBLE_MARKER`); a host without it rejects a tree with `access` props
  (unknown fields are refused), so a driver greps the binary before it sends
  them, as it does for `MIRIN_METAL_RESIDENT`. `MIRIN_METAL_ACCESSIBLE=0`
  turns the tree off, and `=all` publishes it before anything reads it;
  `MIRIN_METAL_ACCESS_CHECK=1` compares every update
  with a tree made from nothing and reports, on stderr, what can be pressed
  or focused and has no name (no label, no words under it; a field with
  neither a label nor a placeholder). `MIRIN_METAL_APP_NAME` needs no check: a host from
  before it ignores the variable. A host whose fields publish their text
  names `MIRIN_METAL_FIELD_TEXT` and says `"fieldText": true` in its
  `protocol` line.
- **Not yet.** Where each character of a field is (character positions:
  a magnifier following the caret, `GetCharacterExtents`), text attributes,
  a label's text as runs, tables, a value's step (`numeric_value_step`), and
  scrolling a node into view on request.

### Embedded surfaces (macOS)

The same `Embed` and input handling work with a macOS stream producer.
The producer listens on a private Unix `SOCK_STREAM` socket. Every packet
in either direction begins with a little-endian `u32` byte length excluding
the length field. The payload starts with the version 1 `u32` kind from
the Linux table below. The first producer message must be `hello` (1)
with version 1. Cursor (4) and text input (5) use the same layouts.

| Kind | Payload following the kind |
| --- | --- |
| 6 | A little-endian `u64` sequence, then a complete JPEG of the viewport |
| 7 | No payload. Stop the current stream and clear the previous page |
| 8 | Start sharing textures. Three little-endian `u32` values (producer PID, physical width and height) and a fresh random 16-byte token |
| 9 | Remote Core Animation tree. Little-endian nonzero context ID, physical width and height (three `u32`s) followed by a nonzero `u64` sequence |
| 10 | No payload. Ask where the embed is on the desktop |

The host accepts at most 16 MiB per socket packet. JPEG and IOSurface
frames are limited to 8192 pixels per dimension and 16,777,216 pixels per
frame. A broken connection is retried.
An older host closes the connection on kind 8. The producer can reconnect
with kind 6, which a worker decodes into BGRA for the image atlas.

Kind 9 is a macOS extension for a trusted local producer with a live
Core Animation context. Send a new descriptor when the context or its
dimensions change and after reconnecting. The maximum size is 16384
pixels per dimension and 67,108,864 pixels overall. The host attaches the
tree on the UI thread and acknowledges the opening with `presented`.
Subsequent updates reach WindowServer directly. This acknowledgement
does not track individual video frames. Clear with kind 7 before switching
pages. The host detaches the layer on clear, disconnect or removal. This
path requires a matching host and the macOS `CALayerHost` runtime class.

While a kind 9 layer is attached, kind 19 scroll packets also convey
precise trackpad input. The low four bits of `modifiers` keep their
keyboard meaning. Bit 4 marks precise deltas. Bits 8–13 and 16–21
carry the AppKit contact and momentum phase masks respectively
(began 1, stationary 2, changed 4, ended 8, cancelled 16, may begin 32).
Zero means no phase information. Preserve zero-distance phase changes.
Deltas already follow the system scrolling direction and use logical
pixels at every display scale. Discrete wheels keep the original format.

A producer that opens windows of its own, such as a browser's drop-down
lists, sends kind 10 once after `hello`. The host then sends kind 28 with the
embed's top left corner, two little-endian `f32` values in logical pixels
from the top left of the primary display, downwards. It repeats it before the
next pointer press or key after the window moved, and as the embed paints in
another place. The values are negative on a display to the left or above. A
host before 0.1.0-alpha.8 closes the connection on kind 10, as on any kind it
doesn't know, so send it only to a host you ship.

For kind 8, the host registers a Mach receiver named `dev.netko.toasti.`
followed by the token in lowercase hex. It replies on the socket with kind
32, a little-endian `u32` status and the same token. Status 1 means ready,
0 means sharing failed, 2 means letterboxed and 3 means full frame. The
last two report transitions so a producer can correct a stale viewport.
Clear, disconnect and a new request retire the old receiver. A resize
keeps the last frame clipped to the new bounds until its replacement
arrives. Send kind 7 before changing pages to clear the old content.

The producer sends a 40-byte complex Mach message with one IOSurface send
right and a send-once reply right after the GPU finishes writing. Message
IDs `0x544f4153` and `0x544f4154` designate full and letterboxed frames.
Only full frames are imported. The receiver checks the PID in the kernel
audit trailer, port rights, exact dimensions, packed BGRA or RGBA layout,
stride and allocation. A failed import drops that frame and keeps the cast
open without reporting a full frame. Metal samples the resulting Core Video texture
directly. The host drops the reply right when the last scene and GPU
submission release the frame. Only then may the producer reuse the buffer.

Host messages use the same fields as on Linux. `configure` carries physical
pixels and the window scale. Input positions and wheel deltas are logical
pixels. The frame sequence doubles as its buffer id. `presented` acknowledges
the first paint of a sequence, timed from the first presentation in the
host process. It paces the JPEG stream. For shared frames, the high word
of the sequence is the token's first little-endian word with bit 31 set
and the low word counts frames from one. A producer can use the high word
to ignore late paint events when switching pages.

### Embedded surfaces (Linux and Windows)

An `embed` node shows what another process draws, such as a browser engine's web page. Metal draws everything around and over it in the same frame, so the
page gets corner radii, clipping, opacity and overlap like any image.

```json
{"type":"embed","props":{"id":"page","socket":"/run/user/1000/page.sock","fill":true,"cornerRadius":10}}
```

Props: `id` (the connection is kept by it across frames), `socket` (the
producer's absolute socket path), `width`, `height`, `fill`, `cornerRadius`,
`opacity`. A host that takes it names `MIRIN_METAL_EMBED` and says
`"embed": true` in its `protocol` line. macOS uses the stream above.
Platforms without a transport show an empty box. In React:

```tsx
import { Embed } from "@mirinjs/metal";

<Embed socket="/run/user/1000/page.sock" style={{ flex: 1, borderRadius: 10 }} />
```

Frames arrive independently of React updates. The host redraws the path to
each embed when the producer sends a frame, even if the tree is unchanged.
Other branches can still reuse their retained drawing.

**Windows native frames.** The driver listens on a local byte-mode named pipe.
The `socket` value is `\\.\pipe\mirin-embed-<id>#<token>`, with an independent
random 32-hex-digit id and token. Only the part before `#` names the pipe.
The host writes the 32 ASCII token bytes first. The driver must verify them
before accepting input or sending frames. Use a trusted producer running
under the same Windows account. The host duplicates each resource into its
own process. An embed invalidates its view independently of tree updates.

The driver sends fixed 36-byte messages. Each contains nine little-endian
`u32` words. Send `TSF1` (0x31465354), kind, owner PID, handle value, width,
height, row pitch in bytes, byte offset, and a nonzero lease number. Kind 1
identifies a read-only BGRA mapping. Kind 2 identifies a shared BGRA D3D11
texture with an NT handle and a keyed mutex using key zero. Crops use the
same byte coordinates in both modes. Dimensions are limited to 8192 per
axis. Mirin updates one texture per stream and retains it for redraws.

The host prefixes each reply with its byte length as a little-endian `u32`.
It sends the `configure`, `pointer`, `scroll`, `focus` and `key` messages below,
plus `[30, lease, failed]` (three little-endian words) on release. On failure
retry using a mapping. Hold the producer resource and its contents stable
until release or disconnect. Allow two outstanding leases so a new frame
can replace the last one, which stays leased for device recovery. The host
may skip intermediate pictures. Selection messages are Linux-only.

**Linux GPU frames.** `crates/mirin-metal/src/embed/` connects (and connects
again whenever the producer goes), and `Window::paint_dmabuf` in sumi
imports each buffer once through wgpu-hal's Vulkan
`texture_from_dmabuf_fd` and draws it as a polychrome sprite
(`sumi-wgpu/src/wgpu_atlas/dmabuf.rs`). The device needs
`VULKAN_EXTERNAL_MEMORY_DMA_BUF`, which the renderer requests when the
adapter has it. A frame is never stretched: one made for the box's size (to
a device pixel) fills the box, and one made for another size (the frames
sent before the producer has heard of a resize or a slide) is drawn at its
own size from the box's top left, clipped to the box
(`embed::surface::frame_bounds`).

**Protocol, version 1.** The producer listens on a `SOCK_SEQPACKET` Unix
socket. One message per packet, little-endian, a `u32` kind first and the
fields after it in order, no padding.

| Kind | Direction | Fields |
| --- | --- | --- |
| `1` hello | producer → host | `u32 version` (1), first |
| `2` frame | producer → host | `u64 buffer, u32 width, u32 height, u32 fourcc, u32 stride, u32 offset, u64 modifier, u64 sequence`; the buffer fd as one `SCM_RIGHTS` fd the first time a buffer id is sent |
| `3` retire | producer → host | `u64 buffer`: it won't be sent again, and the host drops its import |
| `4` cursor | producer → host | `u32 cursor`: the pointer's shape over the embed: `0` default, `1` pointer, `2` text, `3` crosshair, `4` grab, `5` grabbing, `6` not-allowed, `7` ew-resize, `8` ns-resize, `9` nesw-resize, `10` nwse-resize, `11` col-resize, `12` row-resize, `13` vertical-text, `14` context-menu, `15` copy, `16` alias; an unknown one is the default. Back to the default when the producer goes |
| `16` configure | host → producer | `u32 width, u32 height` (device pixels), `f32 scale` |
| `17` release | host → producer | `u64 buffer`: the host no longer reads it |
| `18` pointer | host → producer | `u32 action` (0 move, 1 down, 2 up, 3 leave), `u32 button` (1 left, 2 middle, 3 right), `f32 x, f32 y` (logical pixels from the top left), `u32 modifiers`, `u32 clicks` |
| `19` scroll | host → producer | `f32 x, f32 y, f32 dx, f32 dy` (logical pixels, positive right and down), `u32 modifiers` |
| `20` focus | host → producer | `u32 focused` |
| `21` presented | host → producer | `u64 sequence, u64 time_ns` (`CLOCK_MONOTONIC`), `u32 interval_ns` (the display's refresh, `0` if unknown): a frame was first painted |
| `5` textInput | producer → host | `u32 enabled`, `f32 x, y, width, height`: whether what has the keyboard in the producer takes text (a text field; never a password), and its caret in logical pixels from the embed's top left. Sent when either changes; forgotten when the producer goes |
| `22` key | host → producer | `u32 action` (0 down, 1 up, 2 repeat), `u32 code` (Linux evdev code, `0` if unknown), `u32 modifiers`, `u8[24] key`: the W3C `KeyboardEvent.key` value ("a", "A", "Enter", "ArrowLeft", "Unidentified") in UTF-8, cut to whole characters and padded with zeros |
| `23` modifiers | host → producer | `u32 fourcc, u32 count` (at most 6), `u64 modifiers[count]`: buffers of `fourcc` can be shown with these DRM format modifiers, one plane each. Sent when the host connects, before `configure`, in as many messages as it takes; each adds to the list |
| `24` compose | host → producer | `u32 cursor`, `u8[48] text`: an input method's composition (a dead key, a compose sequence, an IME's pre-edit) to show at the caret, not yet typed; `cursor` is where in it the caret is, in UTF-16 units. UTF-8 cut to whole characters and padded with zeros. Empty `text` ends the composition without typing it |
| `25` commit | host → producer | `u8[48] text`: text the input method typed, in place of the composition if one is shown. Longer text comes as several, in order, each whole characters |
| `6` clipboardOffer | producer → host | `u32 selection` (0 clipboard, 1 primary), `u32 hint` (1: a secret, kept out of clipboard histories); a memfd as one `SCM_RIGHTS` fd holding the copy whole: entries from the file's start, each `u32` length and MIME type, then `u32` length and its bytes (at most 64 types, 64 MiB). The host answers `selection` |
| `7` clipboardRead | producer → host | `u32 selection`, `u8[128] mime` (padded with zeros); a pipe's writing end as the fd. The host has the selection's owner write that type into it, `text/plain` read as text's best spelling, and closes it at once when there is none |
| `8` clipboardTypes | producer → host | `u32 selection`; a pipe's writing end as the fd, into which the host writes the selection's MIME types, one per line |
| `26` clipboard | host → producer | `u32 flags` (1 clipboard, 2 primary): the selections the host keeps for the producer. Sent as it connects, when it keeps any |
| `27` selection | host → producer | `u32 selection`, `u32 state`: `0` another program's (or the host app's own copy), `1` the producer's offer was published, `2` it was refused (no window focused or no press yet: the producer keeps its copy to itself) |

A press on an embed gives it the keyboard and sends `focus`. An update to
the surrounding UI, such as a new tab title, preserves that focus while
the same id and socket remain reachable. A driver focus command, a press outside, a new focus trap
or a change of producer returns the keyboard to the shell. Keys go to
the focused producer except for `passKeys`. The key value is the character the
key types, or the key's W3C name; with control held a key types nothing and
is named by its character ("c"). `code` is the evdev code sumi's key events
carry (`KeyDownEvent::key_code`, from Wayland's and X11's keycodes); it is
`0` for text an input method commits. A modifier key alone ("Shift",
"Control", "Alt", "Meta") goes down and up as a `key` with `code` `0`,
since sumi reports it only as a change of modifiers; one still held when
the embed loses the keyboard is let go first.

Text of more than one character a keystroke types (an input method's
commit) goes as one `key` down and up per character, `code` `0`, since a
key value holds one.

While the embed has the keyboard and its producer says `textInput`
enabled, the embed takes the window's input method (sumi's
`InputHandler`, as a focused `input` does; `embed/compose.rs`): dead
keys and compose sequences (xkb's compose table) and an IME (text-input-v3)
compose through it. Their composition goes as `compose`, for the producer
to draw underlined in its own text, and what they type as `commit`; the
key that finishes a compose sequence commits its text instead of going as
a `key`. The input method's candidates sit under the producer's caret.
With no text field focused the producer says `textInput` disabled, and
the input method is off, so keys reach the page as keys.

The driver moves the keyboard to an embed as a press does: `{"focus":
{"id"}}` with the embed's id (a host whose `protocol` line says
`"embedFocus": true`; `focus()` on an `<Embed>`'s `ref`, an `EmbedHandle`)
tells every other embed it lost the keyboard and this one it has it, and
`{"blur":{"id"}}` takes it back to the window when the embed has it. A
`focus` line that gives a field or a `focusable` view the keyboard tells
every embed it lost it too, with its held modifiers let go. An
embed behind the shown `focusTrap` is left alone. A browser moves the keys
between pages side by side this way:

```tsx
const right = useRef<EmbedHandle>(null);
// ❖⌥→
right.current?.focus();
<Embed ref={right} socket={pane} style={{ flex: 1 }} />
```

`passKeys` (a host whose `protocol` line says `"embedKeys": true`) names
shortcuts the window hears instead of the producer: a keystroke with
exactly those modifiers skips the producer, down and up, and reaches
`onWindowKey`. A browser lists its own (❖L, ❖T, Ctrl+Tab) and the page
gets the rest:

```tsx
<Embed socket={page} passKeys={["ctrl+l", "ctrl+t", "ctrl+tab", "ctrl+shift+tab"]} style={{ flex: 1 }} />
```

Accelerators are `+`-joined: `ctrl` (or `control`), `alt`, `shift`,
`super` (or `meta`, `cmd`), and the key as `onWindowKey` names it ("l",
"tab", "1").

Modifier bits: shift 1, control 2, alt 4, super 8. Each side skips a kind
it doesn't know, so new kinds stay version 1. A producer paces its frames
to `presented` (Chromium's BeginFrames follow it, so a 120 Hz display gets
120 frames a second); a frame replaced before any paint gets none. A buffer id names one
buffer for the connection's life. The host releases a dmabuf one paint
after a newer one was first painted, so a producer with three buffers never
waits; with two it waits about a frame.

An embed is drawn at its window's rate, so the window's frame limits apply:
30 a second while it isn't the active window or the session is in
power-saver (`inactive_frame_interval`, `low_power_frame_interval`).
`MIRIN_METAL_TRACE=1` traces each frame's arrival, paint, and release
(`embed: frame N (buffer B) arrived` / `painted`, `embed: buffer B
released`), to line up with the producer's own timings.

**Clipboard.** On Wayland the host keeps the desktop's clipboard and
primary selection for its producers (`src/embed/clipboard.rs`): an offer is
published as its own MIME types through the window's seat, with the serial
of the person's last press or key in the window
(`App::write_raw_selection` in sumi, `wl_data_device` and
`zwp_primary_selection_device_v1`), so a page's copy reaches other programs
when it follows the person's own gesture; a paste is read from the owner
straight into the producer's pipe (`App::receive_raw_selection`), never
through the host's memory. Every embed hears `selection` when a selection
changes hands: `1` goes to the embed whose offer it is, `0` to the others.
A producer honours the answer of the connection it offered through, since
each of its windows hears the same change. The copy lives as long as the
host: when the host quits, it goes, as any Wayland client's selection does.
X11 hosts send no `clipboard`, and a producer then keeps its copies to
itself, as one did before.

**Layouts.** The host announces the modifiers its renderer imports and
samples for each format it draws (`Window::dmabuf_modifiers` in sumi, from
Vulkan's `VkDrmFormatModifierPropertiesListEXT`, keeping one-plane ones),
so a producer can allocate tiled buffers, which the GPU draws into and
reads faster than linear ones. On the Radeon 890M that is 4 for each
format. A producer that ignores `modifiers` keeps working with linear
buffers.

**Software frames.** The embed-only fourcc `SHM1` (0x314d4853) uses the
same frame, release and retire messages. The first frame supplies a read-only
shared memory fd. Pixels are premultiplied BGRA, with stride exactly
`width × 4`, zero offset and modifier, and a file exactly `stride × height`
bytes long. Both dimensions must be 1–16384 and the file at most 128 MiB.
The link reads a fresh snapshot on each frame, even for a known buffer.
The window draws it as a sumi image and can release the previous buffer
as soon as its replacement is painted. This avoids GPU imports for a
software producer. The host still needs its own renderer.

**What a dmabuf must be.** The producer is another process, and a layout
that isn't the buffer's makes the driver read and write outside it: on radv
that is a GPU page fault and a ring reset. So the host refuses, with a
logged error and no import:

- a format other than `AR24` (ARGB8888) or `AB24` (ABGR8888);
- `DRM_FORMAT_MOD_INVALID`. `gbm_bo_create` without a modifier list reports
  it; allocate with `gbm_bo_create_with_modifiers2`;
- a linear buffer whose stride is under a row or whose dmabuf is smaller
  than `offset + stride × height`. A tiled buffer's size is the driver's to
  check on import.

radv imports a linear image only with a row pitch that is a multiple of 256
bytes (`ERROR_INVALID_DRM_FORMAT_MODIFIER_PLANE_LAYOUT_EXT` otherwise), so
a producer pads its rows to 64 pixels and still sends the visible width.

**Known gaps.** No sync_file fence yet: the producer must have finished
drawing when it sends a frame. The texture's first use transitions it from
`UNDEFINED` instead of acquiring it from `VK_QUEUE_FAMILY_FOREIGN_EXT`
(Mesa keeps the contents; the spec doesn't promise it). Premultiplied
alpha is ignored, which is right for opaque pages.

A view that holds an embed is never part of a retained subtree
(`retain.rs`): the producer's pictures arrive without the tree changing, and
a kept subtree showed the old one until something else drew the window.

**DMA-BUF imports in the Dashi VM.** Under Venus, gbm allocates through virgl,
and Venus can't import those buffers. With tight rows `vkCreateImage`
refuses the layout; with padded rows Venus aborts the process inside
`vkGetMemoryFdPropertiesKHR` (`vn_relax`), where no caller can catch it.
Check DMA-BUF imports on real hardware. Software producers can send the
`SHM1` frames described above.

### macOS

sumi renders through Apple’s Metal API. The host enables
`sumi-platform/font-kit` for Core Text. Without it the fallback text system
measures labels but draws no glyphs. The macOS arm64 CI run includes
[a headless test](../crates/mirin-metal/tests/macos_text.rs) that rasterizes
a system font glyph and checks for visible pixels.

On Apple Silicon, the Rust examples, React counter, Inks demo and light
and dark component galleries ran with Rust 1.99 and
`--features sumi-platform/runtime_shaders`. The Metal UI interaction check
(`packages/metal-ui/bench/parts-check.tsx`) exercises menu, dialog,
select, slider and popover interactions through the simulation channel.
See [Getting started](getting-started.md) for the Xcode prerequisites.

### Windows

The Windows backend targets DirectX. Metal has yet to be verified there.

## 5. Milestones

- **M0 — alpha imported** ✅ (2026-10-29). Crate + package renamed to Metal,
  builds standalone on Fedora, `bun test` / `tsc` / biome / `cargo test` /
  `cargo clippy -D warnings` / `cargo fmt --check` pass, stdio demo renders and
  applies updates on Wayland and X11.
- **M1 — real app loop.** 🚧 **Anko runs on Metal** (`apps/metal` in the Anko
  repo, 2026-10-29): React in Bun calls Anko's service/repository packages
  directly, and the sidebar, SQLite connection form, query editor, and results
  table render through GPUI; verified on Fedora/KDE by driving the whole flow
  with the keyboard (Tab, typing, Ctrl+Enter). Text input (`<TextInput>`, renderer-owned buffer,
  caret, focus, paste, change/submit events), scroll views, hover, borders,
  alignment, truncation, and monospace text landed 2026-10-29 and were driven
  with synthetic keyboard input on Fedora/KDE. Text selection landed
  2026-11-06 and tree patches landed 2026-11-10. See section 2 for today's
  elements and interaction support.

The remaining milestones describe proposed work in the
[runtime design](metal/spec.html).

- **M2 — in-process transport.** Measure `libmirin_metal` and a Worker event
  channel against the stdio host.
- **M3 — packaging.** Build distributable Linux apps. Today the
  `mirin-metal run` command launches an app and the release workflow packages
  the host's source.
- **M4 — desktop services.** Extend the app surface with system menus, tray,
  dialogs, clipboard, shortcuts and notifications.

## 5b. Performance

The [Mirin Store guide](metal/store.html#evidence) compares parent
state, memoization, selectors and keyed subscriptions on identical trees.
Run `bun bench/store.tsx` from `packages/metal` for driver timings and
wire equality. The [native scene check](metal/store.html#decision) covers
settled output and recovery after a rejected patch. [Latty](metal/latty.html)
adds a PTY workload with real styled output, a moving cursor, one changed
row, repeating screens and unique redraws. The [Bun 1.5 replay](metal/engine.md#frame-construction-with-bun-15-2026-12-19)
compares the two release hosts on the same commands and reports parsing
separately from scene construction. No new host capability is required.

Write a line as both drivers do: no spaces, a node's `type` first, then
`props`, then `children`, an op's `op` first, and equal props in the same
order with only the `id` between them different. The host reads that shape
itself (`src/tree/read.rs`): a screen of thousands of nodes has a handful
of looks, so a node's props are compared with the bytes of the ones seen
before, and nodes with the same props share them (`Look`). Only the id is a
node's own, kept in place when it is short, as a text's words are
(`src/tree/short.rs`). Props are kept from the second time they come, 256
of them at most. Any other shape is read by serde as before, whole line at
a time, straight into its kind when the tag comes first
(`src/tree/tagged.rs`); a tag that comes later is taken too, but serde has
to copy everything inside the node to find it, once for each view around it.
`cargo test --locked --release --lib patch::intake -- --ignored
--nocapture` measures a screen that comes and goes whole: reading,
applying and freeing it.

For prop-only commits the driver skips move planning. The host keeps a
checked child offset in the ID index, falls back to an ID scan after a
shift and drops the index on rollback. A successful batch of at most
eight sets can reuse the checked paths to find the affected rows of
every enclosing virtual list. The host validates every path before it
changes row copies. It keeps the original height invalidation interval.
A held frame may still require cloning a shared vector. A structural edit,
a changed scroll view, a possible wrapper change or an invalid path uses
full synchronization.

The [retained drawing update](../crates/mirin-metal/src/retain/bumped.rs)
walks these same paths when a patch only sets nodes: each kept subtree on
the way to a node set gets a version of its own, once, and keeps its traits
or the walk gives up. The rest of the table is asked about as a frame
renders it (`retain/table.rs`), as after any other change.

Both `bench/native.tsx` and `bench/stress.tsx` can sample a visible
macOS host. They use `ps` for process CPU and resident memory. The
per-thread adapter CPU counter needs Linux. The stress JSON indicates
this with `adapterCpuAvailable`. The dashboard's three-second idle
sample starts while a field may still be blinking. To measure a steady
field, set `MIRIN_METAL_CARET_BLINK=0` on both hosts. The
[dashboard comparison](metal/store.html#dashboard) includes the
larger-tree measurements and the separate resize follow-up.

For a resize, `frame` and `frameP95` describe the first render at the
new width. `renders` counts all render traces from the first resize
command through the last 300 ms settling interval. `totalFrameMs` is
their combined duration. Repeated presentations of an existing scene
do not add render traces. `cpu` reports process CPU per requested
resize including activity between widths. Use `--trace=<path>` to
inspect individual frames and the number of retained drawings moved.

`bun bench/native.tsx` in `packages/metal` opens `scenes`
(`bench/scenes/`, a dozen dense screens built from `@mirinjs/metal` alone)
in an off-screen virtual compositor (`startHeadlessDisplay()`, which runs
`kwin_wayland --virtual`; `--visible` uses the desktop, or a nested
`dashi-comp`), clicks between two screens and scrolls the sidebar's list
through the simulation channel, and splits each click into driver,
transport, and frame stages from the host's `MIRIN_METAL_TRACE=1` log.

**Where the numbers below come from.** Until 2026-12 these benches lived in
`packages/metal-ui` and drove its example browser: the shadcn/ui port's
every example behind a filtering sidebar (~900 nodes on screen, the
866-node tree below). The port was removed (section 2b). Every number in
this section labeled "example browser" was measured on that shadcn example
browser and stays as history; the same benches now run on `scenes`, whose
numbers are not comparable to them. For CPU profiles, build the host with
`--features profiling` and set `MIRIN_METAL_PROFILE=<path>` (folded stacks;
`MIRIN_METAL_PROFILE_SECS` long, after `MIRIN_METAL_PROFILE_AFTER` seconds,
to leave the first frames out; `bench/stress.tsx --only=scroll` runs one
scenario). A host built so also traces, with each frame, the instructions
and CPU cycles the window's thread ran in user space (`src/counters.rs`,
the kernel's `perf_event_open`; Linux on x86-64): a frame's time moves by
0.3 ms between two runs of one host while the machine builds something
else, its instructions do not, and `bench/stress.tsx --low` prints their
medians beside each scenario's tenth-percentile frame.

Findings and fixes (2026-10-29, release host, 866-node tree, medians):

| | before | after |
| --- | --- | --- |
| click → painted frame | 50.4 ms | 20.4 ms |
| full frame (GPUI layout + paint) | 17.5 ms | 1.2 ms |
| scroll frame p95 | 18.4 ms | 1.7 ms |

- GPUI lays out the whole window every frame (taffy, no cross-frame cache);
  layout was ~60% of each frame. Long scroll lists are now virtualized.
- `flex: 1` used to grow from the content size, so each nested `flex` level
  re-measured the whole subtree. It now grows from a zero basis, which is
  also what CSS `flex-1` and React Native `flex` mean.
- The host woke on a 16 ms poll; it now wakes when a message arrives. Lines
  are parsed once and the tree is shared per frame instead of deep-copied.
- React ran its development build because Bun leaves `NODE_ENV` unset
  (2–3× slower renders); `packages/metal-ui/bunfig.toml` defined
  production then. Apps should do the same until the Metal runner sets it.
  (`mirin-metal run` sets it now, section 6, and the benches run React's
  production build through `bench/lib/production.ts`.)
- Debug builds optimize dependencies (`[profile.dev.package."*"]`); unoptimized
  GPUI/taffy made the debug host several times slower.

- The Vulkan loader opened every installed driver. On a hybrid laptop that
  mapped NVIDIA's whole stack into each app even though rendering ran on the
  AMD GPU (host RSS 389 MB). The host now asks the compositor for its main
  device (`linux-dmabuf` feedback) and sets `VK_LOADER_DRIVERS_SELECT` to that
  device's driver before GPUI starts (`gpu.rs`): 87 MB, and the discrete GPU
  can stay suspended. User `VK_*` driver variables win; `MIRIN_METAL_GPU=all`
  opts out. The virtual display forces Mesa EGL so it composites on the same
  GPU a real session does.
- Idle cost: no frames and ~20 ms of host CPU per 5 s with the example browser
  open.

- Layout fidelity (same day): `bench/shot.tsx` screenshots examples in a
  private virtual KWin session (own D-Bus, so Spectacle talks to it) for
  visual review without touching the desktop. Fixes it drove: native grid and
  `has-*` (above); text min-content; a taffy fork for fit-content flex base
  sizes (`forks/taffy/MIRIN.md`); flex's zero minimum no
  longer overrides explicit `min-w`/`min-h`; `w-full` on inputs is width,
  not growth; the full Tailwind v4 palette (generated).

- Opening (2026-11-05, release host on a private headless weston): a window
  opened on the dark stand-in and showed it until the driver's first tree
  painted. With a driver whose first tree takes 1 s (an app slow to start),
  the stand-in was on screen from 91 ms to 1044 ms; the window now opens on
  that tree and its first frame, at 1063 ms, is the app. Apps whose first
  tree is quick (Dashi's Activity Monitor, Software, Calculator on the
  laptop: the tree is in by ~60 ms) paint their content first, 76–97 ms
  after the host starts, where the stand-in painted 14–38 ms before it.

- Patches (2026-11-10, B3; release host, `bench/stress.tsx` in
  `packages/metal`, ~15k nodes, one card's style or one text per
  update, medians of two runs each, baseline host and this one back to
  back). `driver` is from the simulated input to the last line sent, so it
  includes the host's turn to report the input; `parse` and `apply` are the
  host's trace (whole tree, or patch):

  | | whole tree | patches |
  | --- | --- | --- |
  | sent per update, select / type | 1367 KB / 1367 KB | 0.2 KB / 0.3 KB |
  | driver, select | 12 ms | 1 ms |
  | host parse + apply, select | 11.8–14.4 ms | 0.0–0.1 ms |
  | host parse + apply, type | 11.8–12.6 ms | 0.0–0.1 ms |
  | input → painted frame, select | 364–424 ms | 365–425 ms |

  The driver alone (React and the send on a fake transport, no host): a
  select 13.6 → 0.4 ms; typing 22.3 → 10.4 ms, where typing re-renders the
  whole dashboard (no `memo`) and React's own reconciliation is the rest
  (the stress bench's `driver` for typing, ~165–210 ms either way, waits
  for the host to finish a frame before it reports the keystroke). Before
  `patch::Touched`, a patch walked the whole tree once per kind of host state
  (fields, focus, lists, …): 0.8–1.3 ms of the apply. The frame (GPUI's
  layout and paint, ~130–160 ms at this size) is unchanged by patches and
  dominates; the generations above are what it can use to skip unchanged
  subtrees. On the example browser (`bench/native.tsx`, ~900 nodes, one
  example swapped for another per click): 180.7 → 4.3 KB per click, parse
  1.0 → 0.1 ms, apply 0.6 → 0.6–1.2 ms (the swapped example is inserted
  under a scroll view, so its lists and scroll views are checked), driver
  alone 7.7 → 6.5 ms; its click-to-frame time is the frame's.

- Retained subtrees (2026-11-10; release host, `bench/stress.tsx` with
  patches, medians, two runs each of the baseline host and this one back to
  back on a nested dashi-comp; `hover` now moves the real pointer, sim
  `move`). A frame used to build, lay out, prepaint and paint all ~15k
  nodes whatever changed. Now a view whose subtree renders from its content
  alone (no field, focus, scroll view, virtualized list, height transition,
  drag source or drop target inside) and has at least four nodes is a
  *retained subtree* (`crates/mirin-metal/src/retain.rs`, GPUI fork's
  `elements/retained.rs`): it is built only when its content changed
  (after a patch, its subtree generation; after a whole tree, a comparison
  with the old tree) or GPUI notified it (a hover style; each subtree has a
  small entity for that), its taffy nodes and taffy's cache stay in a layout
  tree kept across frames, and when it lands where it was drawn last frame
  its hitboxes, listeners, dispatch nodes, element states and scene
  primitives are copied instead of drawn. Subtrees nest (a row of cards in a
  grid); one that moved (a row above it grew) is built again and laid out
  detached exactly as its kept nodes sit. `MIRIN_METAL_RETAIN=0` turns it off
  for comparison.

  | stress bench (15k nodes) | baseline | retained |
  | --- | --- | --- |
  | select: frame | 155–157 ms | 5.3–5.8 ms |
  | type: frame | 160–161 ms | 3.6–4.9 ms |
  | hover: frame (`MIRIN_METAL_RETAIN=0` for baseline) | 110–178 ms | 4.3–6.1 ms |
  | patch apply (incl. the retained sync) | — | 0.6–0.8 ms |
  | RSS | 368 MB | 264–267 MB |
  | example browser (~900 nodes): full frame | 1.8–1.9 ms | 1.5–1.7 ms |

  `total` (input to painted frame) stayed 300–450 ms in this environment for
  every host: the nested compositor delivers frame callbacks about once a
  second, so it measures the compositor, not the host. What made it cheap,
  in the forks (`forks/gpui/MIRIN.md`, `forks/taffy/MIRIN.md`): GPUI's layout
  engine no longer clears taffy every frame (it frees only the frame's own
  nodes and subtrees no longer drawn); taffy rounds only nodes a layout
  touched (rounding walked all 15k every frame); a retained subtree keeps its
  elements' states in its own state (GPUI moved every element state between
  two hash maps every frame, cloning a 32-deep id path each time: a third of
  a fully reused frame); and mirin-metal gives a GPUI element id only to
  views that interact (5 of every 6 nodes in the bench needed no state).
  Layout equivalence: `bun bench/layout-check.tsx <grid|browser> <host-a>
  <host-b>` (then in `packages/metal-ui`; now in `packages/metal`,
  with `scenes` in place of `browser`) compares every id'd node's bounds
  after each of a series of interactions (selections that grow a row and
  move every row below it, hovers, typing; example swaps, a list scroll, a
  theme switch, a search): identical to the baseline host on both apps. The
  GPUI fork's `retained` test checks that kept, recolored and moved rows draw
  the same quads, glyphs and hitboxes as drawing everything.

  Left in a frame (profile after): the accessibility tree, rebuilt and
  published whole after every update (~45% of the host's draw time, in
  paint after the traced frame ends; since made to cost what changed, see
  below); copying reused primitives into the
  scene and re-inserting their bounds for draw order (~15–20%); taffy's
  pass over the spine and the changed row (~19%); reshaping the rebuilt
  card's text. A subtree that moves (scrolled, or below one that grew) is
  built again rather than its drawing offset. (All but the first are the
  next entry's; the accessibility tree has its own.)

- Moved and unseen subtrees (2026-11-11; release host, `bench/stress.tsx`,
  medians of two runs each of the host before (`retained` above) and this
  one, back to back on a nested dashi-comp). A retained subtree that landed
  anywhere but where it was drawn was built, laid out and drawn again with
  everything inside it, so a frame that moved content cost what it did
  without retention: a scroll view scrolled one wheel step, or a banner
  above the grid growing, drew all 15k nodes. And rows out of view were
  copied every frame. Now each kept subtree is drawn the cheapest way that
  gives what drawing it anew would (the trace counts them):

  - *reused*: where it was, under the same clip: last frame's drawing is
    copied, as before;
  - *moved*: somewhere else, laid out inside as it was: the same drawing is
    copied there, each hitbox and primitive under the content mask it has
    there (the frame keeps every mask as it was pushed, so the masks inside
    the subtree move with it and are clipped again by the ones around it);
  - *skipped*: nothing of it shows (a row scrolled out, or below the fold
    of an `overflow: hidden` box): it is not drawn at all, and its nodes'
    bounds are still reported, moved with it (`sim::LayoutMap`);
  - *redrawn*: its elements are built again for the layout nodes it kept
    (no layout runs), and the subtrees inside it are each reused, moved,
    skipped or redrawn in turn. A scroll view's content is redrawn at its
    own level every scrolled frame (its rows come and go), which costs its
    own nodes, not its rows'. *apart* counts the ones that could not be
    built onto their nodes and were laid out again as a detached copy, as
    before: elements that differ from one build to the next, and subtrees
    one of whose texts taffy measured again since they were built (what
    the text then holds depends on taffy's cache, not on the layout);
  - *built*: its content changed, or it was notified.

  A drawing is moved only when the copy is exactly what drawing it there
  gives (`forks/gpui/MIRIN.md` has the list): by whole device pixels at a
  scale factor of 1, 2 or 4 (at any, since "Scrolling between pixels"
  below), not sideways when it holds text (until round 4, below), not under the
  pointer (hover styles), and only where it is whole. For the last, a
  subtree drawn anew keeps what its clip hides within 256 px (so a row
  scrolled into view is drawn once, not on every frame until it all
  shows), and remembers where anything was left out. Otherwise it is
  redrawn, which is still far cheaper than it was. mirin-metal lets a
  subtree move unless a view in it has `onLayout` (it must hear of every
  move), and be skipped unless one has `onHover` (it must hear the pointer
  left).

  | stress bench (15k nodes), frame | retained (before) | now |
  | --- | --- | --- |
  | scroll, one 40 px step a frame (p95) | 113.8–114.1 ms (141–142) | 3.8–4.0 ms (4.5–4.6) |
  | grow: a banner above the grid, 12 ↔ 40 px | 110.6–111.3 ms | 3.4–3.9 ms |
  | grow, the grid in a scroll view | 117.0–117.2 ms | 4.1 ms |
  | select | 4.2–6.0 ms | 2.6 ms |
  | select, the grid in a scroll view | 6.1–6.8 ms | 2.3–2.9 ms |
  | type | 3.4–4.0 ms | 1.7–1.8 ms |
  | hover | 4.7–4.8 ms | 2.5–2.6 ms |
  | RSS (both layouts drawn) | 311–315 MB | 266–269 MB |
  | example browser (~900 nodes): scroll frame (p95) | 1.7–1.8 ms (2.2–2.3) | 1.3–1.5 ms (1.9–2.1) |

  What made the frames that reuse cheaper too, from a profile of each:
  replaying a drawing put every primitive into the scene's bounds tree
  again to find its draw order (a third of a frame); a drawing that shows
  what it did is now placed once, as its bounds, its primitives keeping
  their order among themselves. Taffy's incremental rounding walked every
  node below one that moved (4 ms of a grow frame); a subtree moved by
  whole pixels now rounds as it did. A text built again for a kept layout
  takes over the lines the element before it shaped (a row scrolled into
  view was reshaped: 0.7 ms a frame). The scroll frame is now the row that
  comes into view (built once: ~150 nodes, 26 subtrees) and little else.

  Checks: `bun bench/layout-check.tsx scroll <host-a> <host-b>` (in
  `packages/metal`) drives the grid in a scroll view through
  scrolls (whole and half pixels, to the end and back), a banner growing
  above it, and presses and pointer moves by window coordinates, and
  compares every id'd node's bounds and the node each press and hover
  reached: identical to the host before on it, on `grid` and on `browser`.
  With `--scene --env-b=MIRIN_METAL_RETAIN=0` and the same host twice it
  also compares what each frame drew (primitives and hitboxes, with real
  text): identical with retention and without. The GPUI fork's tests
  compare retained frames against drawing everything for moves, partial
  clipping, rows scrolled out and in, a row growing above, subtrees inside
  moved subtrees and a pointer resting over moving rows; they compare what
  is painted over what, since draw order numbers now differ.

- Measuring (2026-11-10): headless Weston has no `wl_seat` (GPUI's Wayland
  client requires one) and headless dashi-comp loses the Vulkan surface, so
  without KWin the benches run with `--visible` inside a nested compositor:
  `dashi-comp --backend winit --no-xwayland -c "bun bench/stress.tsx <host> --visible"`
  (with `DASHI_COMP_SOCKET` set when a session's dashi-comp is running). Read
  `frame`, `parse` and `apply` there; `total` (input → painted frame) also
  waits for the compositor's next frame callback, which the host does by
  design (section 4). A nested dashi-comp only draws when the outer session
  asks its window to (winit `Redraw`), and a surface it did not draw hears
  `wl_callback.done` once a second (`send_frames`' throttle; seen with
  `WAYLAND_DEBUG=1`, done timestamps exactly 1000 ms apart). So with the
  nested window out of sight (screen off, another desktop, covered) `total`
  is 200–400 ms for any host; with it on screen it was ~20 ms. With
  patches and retained subtrees together, a select on the stress bench is
  ~1 ms of driver, ~0.7 ms of apply and ~4.5 ms of frame, where it was ~12,
  ~12 and ~150 ms.

- The accessibility tree (2026-11-10; release host, the host before and
  this one back to back, one to four runs each, medians; `access`, `cpu`
  and the node counts are `bench/stress.tsx`'s new columns). The host
  built the whole tree after every update and handed it to AccessKit whole,
  whether or not the adapter was on the accessibility bus: on the stress
  bench that was twice the frame it followed. Now nothing is built while
  the session has accessibility off, and with it on an update makes and
  hands over what changed (section 4, "What it costs"). `off`, `on` and
  `listener` are `bench/a11y/run.sh`'s modes (below); `this session` is the
  desktop the bench ran on, which has accessibility on and whose shell
  listens for focus changes.

  | stress bench (15k nodes, 7504 accessibility nodes), per update | before | after |
  | --- | --- | --- |
  | select: accessibility, off / on / listener / this session | 6.7 / 9.5 / 9.4–13.1 / 9.3–9.6 ms | 0.0 / 0.1 / 0.1 / 0.1 ms |
  | type: accessibility, off / on / listener / this session | 15.6 / 22.0 / 12.0–22.2 / 12.2–19.2 ms | 0.0 / 0.1 / 0.1–0.3 / 0.1 ms |
  | select: nodes made / handed over (on) | 7504 / 7504 | 3 / 0 |
  | type: nodes made / handed over (on) | 7504–15008 / the same | 4–5 / 2–3 |
  | select: host CPU, off / on / listener / this session | 11.0 / 13.5 / 12.0–20.5 / 11.5–14.0 ms | 6.5 / 6.0 / 5.5–9.0 / 6.5 ms |
  | type: host CPU, off / on / listener / this session | 20.5 / 19.5 / 17.0–27.5 / 16.5–17.0 ms | 6.5 / 5.5 / 7.0–11.0 / 5.5–7.0 ms |
  | hover: host CPU (no accessibility work either way) | 4.5–5.5 ms | 5.0–6.0 ms |
  | RSS, off / on | 244 / 258–262 MB | 240 / 259–261 MB |
  | example browser (~900 nodes, 550 accessibility nodes): per click, on | 0.8 ms, 554 / 554 | 0.4–0.5 ms, 7–14 / 3–9 |
  | example browser: per scrolled frame, on | 0.7 ms, 547 / 547 | 0.2 ms, 1 / 31–35 |
  | example browser: per click, off | 0.5 ms, 554 / 0 | nothing |

  `accessibility` is time on the window's thread after the frame (so not in
  `frame`); host CPU is user + system for every thread per update over the
  scenario (10 ms ticks, 20 updates: ±0.5 ms, and other builds ran on the
  machine: two runs whose frames took twice as long are left out of the
  hover row). The select changes one card's colors, which a screen reader
  never hears of: three nodes are made on the way down to the card and none
  differs. A first whole tree costs what it did (12–30 ms at 7504 nodes,
  most of it AccessKit taking the nodes). With accessibility on a host
  keeps the tree three times (the host's, and AccessKit's two) and its
  nodes on the bus: about 17 MB at 7504 nodes, as before. What the listener
  heard over a run (names changed, focus, the window activating) was the
  same from both hosts, and so is the AT-SPI tree read back after each of a
  series of steps (below).
- Measuring accessibility (2026-11-10): whether a host's adapter is on is
  the session's `org.a11y.Status.IsEnabled`, which a real session keeps as
  a setting, so `packages/metal/bench/a11y/run.sh <off|on|at> <out>
  <command…>` runs a bench on a private session bus with its own
  accessibility bus and registry: `off` (IsEnabled false), `on` (true,
  nothing on the bus but the registry), or `at` (true, with `listen.py`
  registered for the events a screen reader listens to and asking each
  event's source what it is). Nothing in it touches the person's session.
  Inside such a run `bench/a11y/dump.py "<app name>"` prints the app's
  whole AT-SPI tree (roles, names, states, extents, actions, text): the
  example browser driven through `layout-check.tsx`'s steps gives the same
  dump, to the byte, on the host before and after the tree was kept.
  `kill -USR1 $A11Y_STATUS_PID` flips IsEnabled under a running app, as
  turning a screen reader on or off does: an idle app's whole tree is on
  the bus at once (no frame is painted for it), it leaves the bus and
  builds nothing while off, and is whole again, as the app then is, when
  turned back on.
- The first frame of a page that comes back (2026-12-23; release hosts, a
  wall of 2,500 cards against a list of 500 rows, switched every 150 ms by a
  real pointer in a nested session; three runs of each host in turns):

  | per switch | before | after |
  | --- | --- | --- |
  | host CPU, every thread | 40.0–41.6 ms | 28.1–31.6 ms |
  | instructions, every thread | 259 M | 165 M |
  | the host's memory, before and after the run | 92, 110 MB | 74–76, 90–94 MB |

  The wall's first frame alone went from 266 M instructions to 120 M, the
  list's from 23 M to 12 M (window thread, a host with `profiling`). By what
  each saved in the wall's:

  - Rows under the view were built to be measured, thrown away, and built
    again when they showed (`List::count_unseen`, section 2): 74 M.
  - Taffy measured the narrowest and shortest every item could be, also of
    one that never shrinks and is at its set size, where that clamps nothing
    (`determine_flex_base_size`): 34 M.
  - A text was shaped again when it had been out of sight for two frames.
    The last 512 to 1,024 such lines are kept (`Resting`): 37 M.

  Besides, a list kept a copy of every row and compared the copies with the
  tree's; now it keeps a hash of each row's id and the generation it was
  brought in line with, and reads the rows from the tree (`list/sync.rs`).
  That is 19 M of a switch, and the memory.
- A page that comes back, built with less (2026-12-27; release hosts, the
  same wall and list, memoised, one or two runs of each host; instructions of the
  app and the host together, of which the app's own React is about 79 M):

  | per step, instructions | before | after |
  | --- | --- | --- |
  | a tab switch | 160.9 M | 122.3 M |
  | a resize step | 23.8 M | 13.8 M |
  | a scrolled step, wall and list | 12.8, 3.1 M | 10.8, 2.7 M |
  | a hover | 6.5 M | 5.9 M |

  - Taffy solves a plain box (lengths, one line, in flow) with a solver of
    its own that answers to the bit what the general one does, and nodes of
    one style share it (`forks/taffy-next/MIRIN.md`).
  - A view or text that only draws is a `sumi::plain_box`, not a `Div`: no
    listeners, no element state, and a look worked out once for all nodes
    that share their props (`render/boxes.rs`). `render/boxes_tests.rs`
    compares the two on random trees. Whatever makes a view more than a box
    has to be told to `only_draws`.
  - The bounds tree keeps small bounds in a grid of 64 px cells, and in its
    tree only what is large or crowded (`bounds_tree/cells.rs`).
  - A patch is walked once for what it adds and what the pointer may hover
    in it, and the retained subtrees it touched are brought in line without
    a walk of the tree (`retain/table.rs`).
- A glyph placed from its line, down as across (2026-12-23; release hosts,
  a wall of 2,500 cards scrolled 15 px a step by a real pointer in a nested
  session, 500 steps, two runs of each host in turns). A card's subtitle
  has its baseline 0.0015 px from a half pixel. Past device pixel 512 an
  `f32` is too coarse to say on which side of the half a moved one falls, so
  five of the sixteen rows in view were drawn again each step. The line's
  device position and the glyph's distance from it are now rounded apart
  (`place_glyph_y`), as they are across, and only the rows the view's edges
  cut are drawn. Where scaling is not exact, or the line is on no exact
  position, the baseline is rounded as before.

  | per scrolled step | before | after |
  | --- | --- | --- |
  | host CPU, every thread | 7.6–8.5 ms | 3.2–3.6 ms |
  | instructions | 35.1–36.0 M | 13.4–13.5 M |

- Accessibility nobody reads (2026-12-23; release hosts, a wall of 2,500
  cards against a list of 500 rows, switched every 150 ms by a real pointer
  in a nested session; accessibility on and the Dashi shell's focus watcher
  the only listener, as on the laptop):

  | per switch | before | after |
  | --- | --- | --- |
  | host CPU, every thread | 150–155 ms | 41 ms |
  | signals to the bus | 15,500–21,000 | 0 |
  | the host's own memory after the run | 146–149 MB | 101 MB |

  The CPU is what the host takes with `MIRIN_METAL_ACCESSIBLE=0` (40–43 ms).
  The first call of a reader took 2 ms on a window of 204 nodes, its whole
  tree being built, handed over and put on the bus meanwhile.
  `bench/a11y/extents.tsx` gives the same 21 dumps, byte for byte, from the
  host before and this one, the first of them being the first read.
- Accessibility when content moves (2026-11-11; release host, `host-r2`
  and this one back to back, three runs each on the stress bench and two
  on the others, medians; accessibility on, as it is in the session the
  benches ran in). A content change cost 0.1 ms of accessibility work, but
  a move cost what the tree's size did: every kept node's bounds were
  compared after any frame in which the layout's revision moved, and it
  moved on frames in which no bounds did (a subtree drawn anew after a
  frame it was reused in counted as newly painted, so a select or a hover
  paid 1.2–1.4 ms for 2500 comparisons that found nothing); a scroll or a
  banner growing above the grid handed AccessKit every node that has
  bounds (2500: 11–14 ms on the window's thread, after a 4 ms frame), and
  its adapter sent one `object:bounds-changed` a node from its own thread
  (2500 signals a scroll step, 122 500 over the bench's 48 steps and the
  switch before them), so a step cost 28 ms of host CPU.

  Now what moves as one is one node, and the layout says what moved
  (section 4, "Bounds"): a scroll is the transform of the scroll view's
  content, a banner that grows is the transform of the grid's retained
  subtree, and neither tells the bus anything, because no node a client
  sees changed its own bounds. The answer to `Component.GetExtents` is
  AccessKit's sum of the transforms above a node, so it is current as soon
  as the frame is published: nothing waits to settle.

  | stress bench (15k nodes, 7504 accessibility nodes), per update | before | after |
  | --- | --- | --- |
  | select: frame / accessibility / nodes made, handed over / host CPU | 2.6 / 1.4 ms / 3, 0 / 6.5 ms | 2.7 / 0.1 ms / 5, 0 / 5.0 ms |
  | hover | 2.7 / 1.2 ms / 1, 0 / 4.5 ms | 2.7 / 0.0 ms / 0, 0 / 4.0 ms |
  | grow (every row moves) | 4.0 / 13.3 ms / 2, 2501 / 30 ms | 3.8 / 0.1 ms / 2, 2 / 5.8 ms |
  | grow, the grid in a scroll view | 4.0 / 13.7 ms / 2, 2500 / 31 ms | 4.0 / 0.1 ms / 3, 1 / 6.7 ms |
  | scroll, 40 px a frame: frame / host CPU a step | 4.1 / 28.1 ms | 4.2 / 6.0 ms |
  | scroll: accessibility / nodes made, handed over | 13.8 ms / 1, 2500 | 0.04 ms / 1, 1 |
  | scroll: signals on the accessibility bus a step, nothing listening | 2500 | 0 |
  | scroll: the same with a listener registered for bounds changes (host CPU a step) | 2500 (34 ms) | 0 (5.6 ms) |
  | nothing retained, grow, with that listener: bounds signals an update | 2501 | 2501 (it asked for them) |
  | grow: signals an update | 2501 | 0 |
  | nothing retained (`MIRIN_METAL_RETAIN=0`), scroll: accessibility / handed over | as above (every card) | 0.2 ms / 1 |
  | nothing retained, grow (every card moves on its own): accessibility / handed over / signals | 11.9 ms / 2501 / 2501 | 12.3–14.4 ms / 2501 / 0 |
  | example browser (~900 nodes), its virtualized list scrolled: accessibility / handed over / signals a frame | 0.2 ms / 14–17 / one each | 0.1 ms / 14–18 / 0 |
  | example browser: scroll frame / host CPU a step | 1.3–1.5 / 2.8 ms | 1.6–1.7 / 2.5 ms |

  What it took:
  - *The layout map* (`src/layout.rs`, out of `sim.rs`) keeps a node by
    where it sits in the group that draws it and a group by where it sits
    in the one around it, so a group that moves changes one place. It
    finds what a frame no longer draws when the frame ends (a group drawn
    anew says again everything in it; `layout/sweep.rs`) instead of
    working it out from frame numbers at every lookup, and names the nodes
    and groups whose place changed (`Changes`). A scroll view's content is
    a group too (`layout/scroll.rs`), so content that is not retained (a
    form: focusable views are never retained) scrolls as one as well. A
    frame in which nothing moved leaves the revision alone: a watched
    node recorded again where it was by a subtree drawn anew no longer
    sends a `layout` event with the bounds it had.
  - *The tree* (`access/place.rs`, `walk.rs`, `follow.rs`) makes such a
    group a frame when a node under it has bounds: 101 more nodes on the
    stress bench (the grid and its rows), none a screen reader sees. Only
    the nodes and frames the layout names are placed again.
  - *The adapter* (`forks/accesskit_unix`) sends `object:bounds-changed`
    only while something on the bus registered for it, and counts the
    signals it makes (the trace's `S signals`).

  The signals were counted on the bus (`bench/a11y/signals.sh` under
  `run.sh on`, and `run.sh at` for the listener, which heard 122 500
  `object:bounds-changed` over a scroll run from the host before and none
  from this one); `bench/a11y/extents.tsx` reads the whole AT-SPI tree
  after each of 17 steps (scrolls, a banner growing, a row coming and
  going, typing, accessibility turned off and on), each the moment its
  frame is painted: both hosts give the same extents for every node at
  every step. The example browser's list is virtualized: its rows were
  drawn in no group, so each row in view still moved on its own (a
  bounded number: the rows in view), now without a signal each (one
  group since round 4, below).

  Evaluated and not done: holding bounds back while content moves and
  publishing them once it settles. A client must be answered with current
  bounds whenever it asks, so the adapter would have to take what is held
  from the window's thread before it answers any call (every interface
  method of the fork, or a wait on the window's thread from the bus's);
  with frames a move that is one transform has nothing to hold. What is
  left is nodes that each move on their own (a reflow, a window resized,
  content that is in no group): they are handed over as before, about
  5 µs a node on the window's thread (1 µs to make it, 4 µs for AccessKit
  to take it), and send nothing unless something listens.

- **The driver (2026-11-11).** With the host cheap, the app's own Bun
  process is the larger half of what an app costs, so it has benches of its
  own, on a stand-in host (a transport that announces the patch protocol and
  counts lines: no process, no compositor, so nothing is timed by a frame
  callback): `packages/metal-ui/bench/driver.tsx` (now
  `packages/metal/bench/app-driver.tsx`, on `scenes`; `startup`: fresh
  processes, wall and CPU to each part of the start; `interact`: per switch
  of example, character typed, theme toggle and window resize on the example
  browser, with `--profile` the main thread's samples by part, taken with
  JavaScriptCore's sampling profiler through `node:inspector`; `memory`: the
  heap after the start and after rounds of 50 interactions; `record`: every
  line sent over a scripted session) and `packages/metal/bench/driver.tsx`
  (a keyed list of 2,500 memoized rows changed sixteen ways, `--scale` for
  how each grows). Measured on the Ryzen laptop, medians of interleaved runs
  (the machine was shared: ±30% between runs, the ratios repeat):

  | example browser, driver alone | before | after |
  | --- | --- | --- |
  | start: modules loaded | 46 ms | 31 ms |
  | start: first tree sent, wall / CPU | 68 ms / 117 ms | 48 ms / 92 ms |
  | start: the example's tree sent, wall / CPU | 76 ms / 147 ms | 55 ms / 109 ms |
  | heap in use / RSS after the start | 10.6 / 79 MB | 6.8 / 68 MB |
  | heap after 200 interactions / RSS at rest | 11.8 / 82 MB | 9.9 / 75 MB |
  | switch example: event → patch sent, CPU | 5.8 ms, 9.9 ms | 5.1 ms, 8.8 ms |
  | type a character in the search field | 1.9 ms | 1.6 ms |
  | toggle the theme (every node set, 89 KB) | 7.9 ms | 4.8 ms |
  | window resized by a pixel | 6.3 ms | 0.24 ms |
  | with the real host (`bench/native.tsx`): press → last patch sent | 7.0 ms | 6.0 ms |
  | with the real host (`bench/footprint.tsx`): spawn → first content frame | 105 ms | 93 ms |
  | with the real host: driver CPU by that frame (10 ms ticks) | 210 ms | 130 ms |
  | with the real host: driver RSS / PSS / anonymous | 71 / 48 / 40 MB | 62 / 40 / 32 MB |

  `bench/layout-check.tsx browser` against round 2's host on both sides
  is identical with the driver as it is now. What the lines sent are did
  not change: the wire record of a session that opens all 243 examples,
  hovers, types in and presses inside each, types in the search field and
  toggles the theme (826 lines, 2.2 MB; timers on the session's own clock,
  `Math.random` seeded, so one build records the same bytes twice) is
  identical before and after, to the byte, for a host that takes patches
  and for one that takes whole trees, and so is the list bench's
  (`--record`). What changed, by what it bought:

  - *Icons.* `@mirinjs/metal-ui/icons` imported the whole `lucide` package
    and made 2,271 components over it: 22 ms and 16 MB of every start. An
    icon now names its file of `lucide` and reads it when it first renders
    (`createLucideIcon(name, () => require(…))`), the twenty icons the
    components themselves draw carry their data in a module of their own
    (`core.generated.ts`: a process's first `require()` costs 2 to 4 ms),
    and every icon is marked pure, so a bundle keeps only the ones used. A
    module with 6,800 exports still costs a start from source 13 ms and
    11 MB however little each does (the browser's first tree goes out at
    33 ms without it, at 48 with): an app that imports no icon of its own
    doesn't load it, and `@mirinjs/metal-ui/icons/create` has
    `createLucideIcon` alone, for one that wraps the few it draws over
    their vector data (an `IconNode`, as one file of `lucide` exports).
  - *Modules.* `date-fns` came whole for six functions (250 modules: 12 ms,
    40 ms of CPU, 9 MB for any app importing `@mirinjs/metal-ui`'s entry)
    and `node:crypto` for one hash (3 ms): each function from its own file,
    `Bun.CryptoHasher`. Importing the whole entry: 52 ms, 90 ms of CPU and
    34 MB → 12 ms, 25 ms and 9 MB.
  - *Class strings.* Every element translated its class string when it
    mounted and when the theme changed. A string is now split once, and its
    style kept per theme (by the tokens' values) and per what its variants
    resolved to (`src/tw/cache.ts`; frozen, shared by every element with
    that string): the first render translates each distinct string once,
    and a theme toggled back finds its styles.
  - *Resize.* The window's width was part of the theme every element reads,
    so each pixel of a resize re-rendered the whole app (6 ms a step here)
    to send nothing. Elements now read the theme through `useStyleTheme()`,
    whose width is the widest breakpoint reached: it changes when one is
    crossed. `useTheme().viewportWidth` is still the width.
  - *Per element.* The `has-*` owner hooks make nothing for an element that
    owns no registry (six hooks → three), attributes are collected in one
    loop. Of a switch's 6.2 ms on the main thread, React is now 2.9 ms,
    metal-ui 1.6 ms (it was 2.7), the host config, commit log, tree sync
    and serialization 0.5 ms; the rest is the app's own render and the
    bench finding the node to press.
  - *Lists.* A commit's `removeChild`/`insertBefore` searched the parent's
    children from the start each time, and a new child was searched for
    before it was added: a commit of n mutations now looks beside the last
    one first, and a new child is searched for in no list; ids are spelled
    once per node. Removing 2,500 rows: 2.4 → 1.2 ms; changing every row's
    text: 6.0 → 4.2 ms; a swap's share that is ours: 3.4 → 1.6 ms. What is
    left in the large operations is React's: its commit looks for each
    placed fiber's next sibling past every other one placed (`getHostSibling`),
    so 2,500 rows appended to 2,500 in one commit take 15 ms and 5,000 to
    5,000 take 45, more than half of it there, and swapping two rows 2,480
    apart is 2,480 moves, 12 ms of it and 145 KB of patch.
  - *Whole trees.* A whole tree (the start's three, a resync, every commit
    for a host without patches) writes a view's or an input's head again
    only for props React has replaced since it last did: the browser's
    92 KB with nothing changed, 2.3 → 1.3 ms. `lastTree()` still works
    every head out, so the tests' check against it reads no kept copy.
  - *The start's environment.* `driverEnv()` and `mirin-metal run`
    (section 6): React's production build for an app outside this
    repository (its development build takes a third longer and 40% more
    CPU to the first tree, 90 ms and 168 ms of CPU where production took
    67 and 120 in the same run, and 8 MB more), and one collector thread.

  Idle: nothing of Metal's wakes the driver (no timer of its own, no event
  from an idle host). The 240–760 wakeups per 5 s measured after the start
  are Bun's collection timer, which ticks every second for about half a
  minute after the heap last changed size; each collection wakes
  JavaScriptCore's seven helper threads. 45 s after the start the driver
  makes no wakeup at all in 5 s. With `BUN_JSC_numberOfGCMarkers=1` the
  half minute after activity costs 40 wakeups per 5 s instead of 500;
  `BUN_GC_TIMER_INTERVAL` (ms) or `BUN_GC_TIMER_DISABLE=1` take the rest
  to 5.

  Not landed, with numbers. *A bundle*: the same entry built with
  `Bun.build` (`target: "bun"`, minified, `process.env.NODE_ENV` defined)
  sends its first tree at 32 ms where the source takes 65 in the same run,
  with 64 ms of CPU for 116 and 13 MB less; with `--bytecode` (CommonJS
  output) 21 ms and 49 ms of CPU. Before the icons were pure a bundle
  bought little (58 ms: it evaluated all of `lucide`). So packaging (`mirin
  build` for Metal, as Dashi's applets already do) should emit one
  `main.js` per app (ESM, or CommonJS with bytecode when the entry has no
  top-level `await`), with React inside it once, the app's files beside it
  for what it reads through `import.meta.dir`, and no `import()` of a path
  made at run time (the example browser's own, which is why it is not
  bundled here); start it with `driverEnv()`. *Bun's transpiler cache*
  already saves 10 to 18 ms of a start from source (off: 55 ms to load the
  modules for 37). *The first tree goes out three times*: the host says it
  takes patches as it starts, but the driver is rendering by then and reads
  that after its first commits, so it sends the tree without ids, the same
  bytes again after a commit that changes nothing (the overlay layer
  learning its view: 3 ms and 10 ms of CPU), and a third time with ids
  (three serializations, three parses of 90 KB). Waiting one turn of the
  event loop for the host's word sends it once, and the overlay layer could
  reach its portals without a commit; both change the lines sent (fewer of
  the same), and the first showed nothing above the noise in two runs.
  *JavaScriptCore options*: `BUN_JSC_useDFGJIT=0` saves 10 MB and 18 ms of
  start CPU and makes a switch 7.3 ms for 5.2; `BUN_JSC_useJIT=0` leaves a
  47 MB driver whose switch takes 22 ms;
  `BUN_JSC_numberOfDFGCompilerThreads=1` saves 15 ms of start CPU for
  nothing measured; `--smol` costs 30 ms of it.
  *Coalescing moves* in the tree sync (the fewest moves for a parent's new
  order, instead of React's) would send a swap as two ops, not 2,480; the
  12 ms React spends placing them would remain.

- **The driver at rest, its start, its fibers (2026-11-11, round 4).** What
  round 3 left open on the driver, measured on the same Ryzen laptop with
  the real host (`ref/host-r3`, `bench/footprint.tsx`, two rounds of three
  runs, interleaved with the driver as it was) and on the stand-in
  (`bench/driver.tsx` in both packages). Nothing the host draws changed:
  `layout-check --scene` with the driver before and after on `ref/host-r3`
  is identical for `grid`, `browser`, `scroll` and `scroll-fractional` (node
  by node and frame digest by frame digest), and so is the host against
  itself with `MIRIN_METAL_RETAIN=0`.

  | counter app, real host | before (`bun app.tsx`) | round 3's `driverEnv` | now (`mirin-metal run`) |
  | --- | --- | --- | --- |
  | driver idle, per 5 s (6 s after the start) | 17–19 ms CPU, 651–685 wakeups | 1.3–1.5 ms, 17 | 0.3–0.5 ms, 4–5 |
  | driver threads | 16–17 | 10 | 4 (bundle), 10 (sources) |
  | driver RSS / PSS / anonymous | 29.7 / 9.7 / 7.6 MB | 29.2 / 9.2 / 7.0 MB | 24.4 / 6.4 / 4.5 MB (bundle) |
  | spawn → first content frame | 54, 57 ms | 56, 51 ms | 52, 52 ms (bundle); 58, 64 (sources) |

  The example browser (which `mirin-metal run` can't bundle: it imports its
  examples by name): idle 27–35 ms of CPU and 669–771 wakeups per 5 s →
  1.2–2.1 ms and 5; 18–19 threads → 11–12; RSS 62 → 58 MB, PSS 35 → 31,
  anonymous 31.7 → 27.5 (fewer fibers). Spawn → first content frame: 94,
  95 ms before; 92, 85 started bare with the new environment (round 3's
  `driverEnv`: 92, 84); 100, 101 through `mirin-metal run`, whose second
  Bun start costs an app it can't bundle 5–10 ms (a launcher that spawns
  apps itself passes `driverEnv()` and has no second start).

  - *Idle.* What woke the driver was Bun's collection timer: once a second
    while the heap changes size, and for thirty seconds after, each a
    collection that wakes JavaScriptCore's helper threads (seven, or the
    one `BUN_JSC_numberOfGCMarkers=1` leaves), and mimalloc's scavenger
    after it. Nothing of Metal's (no timer, no polling: the host's stdout is
    one pending read). `driverEnv()`, and so `mirin-metal run`, now also
    sets `BUN_GC_TIMER_DISABLE=1`, and the driver collects once itself,
    two seconds after its last commit (`lib/rest.ts`: `bun:jsc`'s
    `fullGC`, about 1 ms for the counter, 10–25 ms for the example browser
    after a hundred interactions; `Bun.gc(false)` only asks for a
    collection, which a process asleep in its event loop never finishes).
    After a hundred interactions on the example browser (stand-in) the
    heap 11 s later is 7.4 MB (with the timer, 1.8–7.4 MB, depending on
    where its collections fell), and the driver wakes 5–12 times per 5 s
    instead of 13–24 (350–550 without `driverEnv`). The
    footprint bench now starts apps through `mirin-metal run`, as they run
    (`--launch=bun` for a bare `bun`).
  - *Start.* `mirin-metal run` starts an app from a bundle of itself kept
    in the user's cache while every file it was built from is unchanged,
    and from its sources (building the bundle in the background for the
    next start) otherwise (section 6). Spawn → first tree on a host
    stand-in (a process that announces patches and notes the first line):
    the counter 21.2 ms from sources, 14.5 from the bundle, 21.1 through
    `mirin-metal run` with its bundle; metal-ui's smoke page 47.0, 28.7 and
    31.8. With the real host the counter's start is bound by the host's own
    (GPU context and first frame, ~35 ms of the 52), so the bundle buys
    back the launcher's second Bun start and a little more; the driver's
    memory is what changes there (above). The launcher loads only what
    checks the bundle (no `node:fs`, which alone took 2 ms): ~4 ms to its
    `exec`, 1 ms of it the check.
  - *The first tree, once.* The host says it takes patches as it starts,
    but the driver was rendering by then: it sent the tree without ids,
    the same tree after the overlay layer's commit, and again with ids.
    A transport from `spawnNativeHost` now holds the driver's commits until
    the host has said so (250 ms at most, for a host from before patches)
    and sends the tree once, with ids (section 2, "Negotiation"). Lines
    the host gets: fewer of the same; what it draws: identical (above).
  - *Serializing a view.* A view's head looked at every field a view could
    have (some seventy property misses on a megamorphic style) for each
    view. It now visits its style's own keys and its props (a string
    `switch` each), gathers the fields by slot and writes them as JSON text
    in the order they always had (`lib/view-props.ts`): 0.69 → 0.42 µs a
    view head, over 142k views and inputs the example browser makes, each
    head byte for byte what it was. The wire records (the example
    browser's session, the list bench) are identical to the byte.
  - *Fibers in metal-ui.* An HTML element was its `Box`, `@mirinjs/metal`'s
    `View` function, the host view, a `SiblingContext` provider for its
    place among its siblings and, when it changed what flows down, an
    `InheritedContext` provider; a run of text was `TextRun`, `Text` and
    the host text. A box now makes the host view and text itself and hands
    a child box both values as props on its element; only a child that is
    not a box reads them from context (the port's design, removed since:
    section 2b). The example browser's
    pages: 3,790 → 1,768 fibers (button page, 1,171 host nodes), 3,918 →
    1,859 (card), 4,317 → 2,182 (table). A box also no longer adds or
    drops a provider above its view when what it hands down starts or
    stops differing, which remounted its whole subtree (a cmdk group
    filtered out and back). What it buys per interaction is within this
    machine's noise for most: main-thread time sampled over 80 rounds on
    the stand-in, two interleaved rounds, switching example 6.2, 5.6 →
    5.1, 5.9 ms (badge/button) and 5.7, 5.9 → 4.7, 6.9 (card/table), a
    character typed 2.8, 3.0 → 2.7, 3.6, the theme toggled 5.7, 5.9 →
    5.0, 6.7; React's own share of the badge/button switch, the steadiest
    part of a profile, 2.7 → 1.1 ms. The whole wire-record session (243
    examples opened, pressed and typed in, deterministic) takes 7.23, 7.20,
    7.23 s of CPU before and 7.05, 6.86, 7.06 now. The stand-in's start
    (the example sent, medians of four interleaved rounds of nine) 76 → 69
    ms, CPU 138
    → 122 ms. The session's wire record now differs from
    round 3's there, a set where it had a remove and an insert, 20 KB less
    in all, and the host's tree after every one of its 826 lines is the
    same, ids aside.
  - *React per update.* Nothing in the host config or the tree sync scales
    with the tree: a commit's work is its mutations and the nodes React
    gave new props. The stress demo's whole-grid re-render (on the stand-in,
    production React, 2,500 cards) is 7.4 ms, 65% of it React's own
    (render and the commit's walks), 22% `sameProps` on each of the 12,500
    host nodes it re-rendered (needed to send nothing for them), 1% the
    patch. What the app re-renders is the app's: memoized cards make it a
    card's worth.

- **The driver per update (2026-11-11, round 5).** What a commit costs the
  driver now that the host is cheap, on the same Ryzen laptop, against
  `metal-forks` at `9d618af`, interleaved. The machine was shared with
  three other lanes' builds and benches, which stretched wall times two-
  to threefold from one run to the next, so the stand-in benches now also
  count the main thread's instructions (`bench/lib/instructions.ts`: the
  CPU's own counter through `perf_event_open`, user space only; the same
  work counts within 1–2% across runs, where its time does not). The
  stress bench's app is in `bench/lib/dashboard.tsx`, and
  `bench/driver.tsx --stress` times it on the stand-in: typing, growing
  the banner and selecting a card, as written (an app that memoizes
  nothing: a character re-renders all 2,500 cards) and with its cards
  memoized (`--memo` on the real host's `bench/stress.tsx`), the floor
  for the same app.

  | stress dashboard on the stand-in, production React | before | after |
  | --- | --- | --- |
  | type a character, as written: M instructions / ms | 61.8 / 9.6 | 52.0 / 8.3 |
  | grow the banner, as written: M instructions / ms | 60.6 / 9.3 | 51.9 / 8.2 |
  | type, cards memoized (the floor): M instructions / ms | 6.1 / 0.3–0.5 | 5.7 / 0.3–0.6 |
  | the same, React as the bench starts it (no `NODE_ENV`): type / grow ms | 10.2 / 10.2 | 9.2 / 8.9 |

  | real host (`ref/host-r4`), `bench/stress.tsx`, runs whose frames show a quiet machine | before | after |
  | --- | --- | --- |
  | `driver`, type / grow (ms, whole ms) | 12–13 / 13–14 | 12–13 / 12–13 |
  | `driver`, cards memoized (`--memo`), type / grow | 2 / 3 | 2 / 3 |

  The real host's `driver` column (whole milliseconds, from the simulated
  action through the host and back) doesn't resolve the 1 ms the stand-in
  shows, and runs on a loaded machine read 17–35 ms on either side;
  three of eight were. What it does show: of the 12–13 ms, about 10 is
  this app re-rendering 2,500 cards it doesn't memoize, and memoized the
  same update is 2–3 ms, most of it the trip through the host.

  | list bench (2,500 memoized rows), stand-in: M instructions | before | after |
  | --- | --- | --- |
  | swap two rows | 114.6 | 112.1 |
  | reverse the rows | 104–107 | 108.7 |
  | shuffle the rows | 54.1 | 56.7 |
  | change every row's text | 41.3 | 33.1 |
  | append, insert or remove one row | 6.8–9.3 | 6.9–9.3 |

  | the same list on the real host: KB sent / host's `patch applied` | before | after |
  | --- | --- | --- |
  | swap two rows | 140 KB / 26.6 ms | 0.1 KB / 2.1 ms |
  | last row first | 102 KB / 11.6 ms | 0.1 KB / 2.1 ms |
  | reverse the rows (the same lines; that run's frames were 30% slower too) | 102 KB / 14.5–15.0 ms | 102 KB / 16.8 ms |

  | example browser, stand-in (`metal-ui` `bench/driver.tsx`): M instructions | before | after |
  | --- | --- | --- |
  | switch example (badge ↔ button) | 17.9 | 16.2 |
  | switch example (card ↔ table) | 23.9 | 21.8 |
  | type a character in the search field | 5.36 | 4.85 |
  | toggle the theme | 26.3 | 24.0 |
  | heap objects after the start / after 200 interactions | 73,450 / 83,260 | 71,640 / 81,025 |
  | start: the first tree's render and send, wall / CPU (one quiet run each) | 27 / 70 ms | 22 / 61 ms |

  What changed:

  - *Host components hand their props on.* `View`, `Text`, `TextInput`,
    `ScrollView`, `Svg` and `Image` made their host element with
    `createElement`, which copies the props into a new object; they now
    use React's `jsx`, which keeps the object the app wrote (React
    compares and the host instance holds that one). Metal-ui's box makes
    its host view, its text runs and its list items the same way. The
    components are still the same functions, called the same way.
  - *A `<Text>`'s one string is its own.* `shouldSetTextContent` is true
    for a `<Text>` whose children are one string or number: React makes no
    fiber and no instance for it, and the text node reads it from its
    props (`ownText`, `lib/own-text.ts`); several strings (`#{index}`)
    are nodes as before. The string still takes the id its node took, so
    every id, and the wire, stay what they were.
  - *`sameProps` walks the new props alone.* A host instance keeps how
    many keys its props and its `style` had when last compared, so the
    next compare of a re-rendered node (new props, new style, the same
    keys) walks only the new objects. A style object kept across renders
    compares by identity and is counted again when it is not.
  - *A reorder is sent in the fewest moves* (section 2, "Driver side"): a
    swap of two rows 2,480 apart was 2,480 moves (React places every row
    between them), 145 KB the host parsed and applied one move at a time;
    it is two. A row moved from last to first: one move where React sends
    2,499. A reversed list sends what React sent.

  The wire: the example browser's recorded session (826 lines) is
  identical to the byte before and after; the list bench's record differs
  in two of 33 lines (the swap, 16 KB → 125 B; the shuffle, 15.4 → 15.1
  KB), and the host's tree after every line is identical (applied by a
  model of `patch/`). `bench/layout-check.tsx --scene` on `ref/host-r4`,
  recorded with the driver before and after: every node's bounds and every
  frame's scene digest are identical for `grid`, `browser`, `scroll` and
  `scroll-fractional` (a first `scroll` recording heard four hovers
  before its first step, a pointer crossing the nested compositor's
  window; again, it was identical), and the stress bench with
  `MIRIN_METAL_ACCESS_CHECK=1` reports nothing. With the real host
  (`bench/native.tsx`), a press to the last patch sent is 6 ms before and
  after (whole milliseconds), 4.3 KB a click.

  Evaluated, not landed:

  - *`View` and `Text` as host types.* Taken up in "The driver per mount"
    below.
  - *A leaf element kept across renders.* `View`/`Text` returning their
    last element when their props say the same (handlers identical, style
    shallowly equal, text children equal), so React skips the host node:
    a further 6% on the stress re-render, but a ref hook in every `View`
    (3% more on a list whose rows change), and a `View` called as a plain
    function outside a render throws.
  - *The `has-*` registry without `useId`*, its context read once per box:
    nothing measurable on the example browser.
  - *Children flattened once in a box.* `Children.toArray` clones every
    child element and `placed` clones a box child again; computing
    `toArray`'s keys without the first clone is about 5% of an
    interaction (the profile's `mapIntoArray` and clone), and has to match
    React's key scheme exactly to keep every instance.

  What is the app's and what is React's: the stress dashboard as written
  re-renders 2,500 cards (about 32,000 fibers) per character; of the main
  thread's sampled time React's render and commit walks are 60–65%, the
  cards' own render 12%, and the host config's look at each of the 12,500
  re-rendered host nodes (`commitUpdate`, `sameProps`) the rest. With its
  cards memoized the same update is
  5.7 M instructions and 0.3–0.5 ms. A swap is now two moves on the
  wire, but React's commit still places the 2,481 fibers between
  (`getHostSibling` walks the placed siblings after each: quadratic,
  ~110 M instructions and 7–9 ms on the stand-in); the host's apply of a
  single move is ~2 ms on the stress-sized list (a cost per patch in
  `patch/apply.rs`, not per op).

- **The driver per mount (2026-12-23).** What a new subtree costs the
  driver: switching between a wall of 2,500 cards (12,500 host nodes) and a
  list of 500 rows, styles written inline, nothing memoized. On the
  stand-in, production React, medians of three interleaved rounds,
  instructions on the main thread:

  | | before | after |
  | --- | --- | --- |
  | switch tab: M instructions / ms | 134 / 19 | 74 / 7 |
  | type a character, every card rendered again | 63 / 8.8 | 54 / 6.9 |
  | the first tree | 335 / 42 | 225 / 21 |
  | heap with the wall up (MB, objects) | 21.4, 211,000 | 16.3, 157,000 |

  JavaScriptCore's compiler and collector threads run about as many again
  until an app has been used for a while; they are not in the table. React
  alone, with a host config that does nothing, takes 23 M instructions and
  2.1 ms for the same switch.

  - *A look is written once* (`lib/look-cache.ts`). A node's props after its
    id are its look. The driver keeps the last 32 looks of views and of
    texts as copies of the keys and plain values they were written from, so
    a node that looks like another takes the same string after one compare,
    and the bytes are the same because the string is. A list repeats its
    looks in order, so the one that followed last time is tried first. A
    look with a list or an object in it, a `nativeID` or an
    `accessibilityLabel` is written each time.
  - *A `<Text>`'s several strings are its own too.* `#{index}` was two
    fibers and two instances; strings and numbers side by side are now read
    from the props, as one string was (`lib/own-text.ts`). Only strings
    beside an element are nodes. Strings no longer use up a string's id
    (`r1`), which only a string directly in a view has.
  - *What the host holds is marked on the nodes* (`InstanceBase.held`, the
    number of the tree it went out in), not looked up in a map of every id;
    the map has only the nodes an event can name.
  - *One walk* marks a new subtree and writes it, and its line is added up,
    never joined, so its text is copied once, when it is sent.

  - *`View`, `Text`, `Svg`, `Image`, `Dots`, `TextGrid` and `Embed` are the
    host types themselves*, as `View` is in React Native: the names React
    mounts, typed for JSX as `ExoticComponent`. The function each was cost
    every element on screen a second fiber. On top of the table above:
    type 54 → 38 M instructions, switch tab 74 → 60 M, first tree 225 →
    200 M, heap 16.3 → 14.1 MB. What it changes for an app: they can't be
    called (`View(props)` throws), and `typeof View` is `"string"`. JSX,
    `createElement`, `memo`, `ref`, `key` and `ComponentProps<typeof View>`
    are as they were. `TextInput` and `ScrollView` stay functions: they
    read a context and add a style.

  The wire is the same to the byte: `bench/app-driver.tsx record` (179
  lines over every scene, and with `--whole`), `bench/driver.tsx --record`
  and the wall's session (91 lines, 22 MB) before and after.

- **A line as bytes (2026-12-26).** The same switch, its parts memoized,
  compiled ahead of time as an app ships, on a stand-in host in a process
  of its own; means over both ways, all threads, collections in:

  | | before | after |
  | --- | --- | --- |
  | M instructions | 61 | 47 |
  | M cycles | 32 | 21 |
  | ms, a switch each 10 ms | 7.3 | 5.1 |
  | ms, a switch each 130 ms (a slower clock, pages given back) | 11.6 | 8.7 |

  - *A line is written, not added up* (`lib/line.ts`). It was a string of
    some fifty thousand pieces, flattened, copied for its newline and again
    as UTF-8. Now it is bytes in one buffer kept for the next line (let go
    above 4 MB). A look that repeats is kept as bytes too. `spawnNativeHost`
    takes the bytes (`lib/outlet.ts`); a transport of an app's own, or one
    whose `send` was replaced, gets the string as before. The buffer may be
    written again at once: Bun's pipe copies what the host has not read
    (`test/outlet.test.ts`).
  - *React's own walk forgets a node.* What events look up by id was
    cleared by a second walk through a removed page; React calls
    `detachDeletedInstance` for each node anyway, a moment after the
    commit. Until then an event finds the node and sees it is in no root.
  - *The tree sync is three files*: when to send what (`lib/tree-sync.ts`),
    what the host holds and how a node is written (`lib/sent-tree.ts`), a
    commit as ops (`lib/patch-line.ts`).

  What is left of the 47 M: React 18, the collector 7 (fibers, elements,
  inline styles), comparing looks 8, writing and the rest of ours 14.
  Tried and dropped: finding a look when React creates the node (the same
  cache misses, earlier), `Bun.deepEquals` for the compare (as much as
  the loop at best, six times it for a text's three keys).

  Not landed, for they change what every app is started with (section 6):
  `BUN_JSC_useConcurrentGC=0` takes 5% off the CPU of switches in a row and
  nothing off spaced ones, and holds 44 MB for 74 in use; a full collection
  then stops the app for about 0.3 ms per MB of live heap.
  `MIMALLOC_PURGE_DELAY=3000` saves about 1 ms of page faults on a switch
  after a pause, for some 50 MB more held while in use.

- Scrolling between pixels, other scale factors, rows that come back
  (2026-11-11; release host, `bench/stress.tsx`, medians of two runs each
  of the host before (`moved and unseen` above, built with only
  `MIRIN_METAL_SCALE` added) and this one, back to back on a nested
  dashi-comp, which draws at 1: the other scale factors are
  `MIRIN_METAL_SCALE`, section 6). A drawing was moved only by whole device
  pixels at a scale factor of 1, 2 or 4. A touchpad scrolls by fractions of
  a pixel and a laptop often runs at 1.25 to 1.75, and there every row in
  view was drawn again each frame. Three changes, in the GPUI fork
  (`forks/gpui/MIRIN.md`):

  - *Scroll views paint on device pixels* (section 2): the offset keeps its
    fraction, the content is painted at the nearest device pixel. A frame
    whose offset moved by less than a pixel reuses every row in place; any
    other moves them by whole pixels.
  - *Positions settle on a device grid*
    (`forks/gpui/src/elements/retained/grid.rs`). Why only 1, 2 and 4: taffy
    lays out in whole device pixels, but an element was given logical
    bounds (each ancestor's position divided by the scale factor, added
    up) and every primitive multiplied its own back. At a power of two
    both are exact; at 1.5 each loses a little, by an amount that depends
    on where the element is, so a drawing copied 60 device pixels down
    differed in its last bits from the same drawing made there (and a
    quad's edge sat at 150.99998 where layout said 151). Now a node is
    placed from its device position and the offset around it in one
    division, and a device position within 1/64 px of the grid (eighths of
    a device pixel) is that grid point: for primitives, their masks,
    layers, hitboxes and content masks, with retained subtrees or without.
    A move is a whole number of device pixels between grid points, applied
    to the grid point. What is farther than 1/256 px from the grid keeps
    its subtree from moving along that axis: a shadow one logical pixel
    down at 1.1 (no float holds 1.1), an underline at a fraction of a
    pixel. An icon rounds from its settled position, a half always up (at
    1.5 half of all icons sit on a half pixel). At a power of two nothing
    is settled: every position is what it was.
  - *A row out of view keeps its drawing*
    (`forks/gpui/src/elements/retained/parked.rs`). A subtree nothing
    shows of left the frame, and its drawing with it, so a row scrolled
    out and back was built again: half of a scrolled frame. Its drawing is
    now taken out of the frame it was last in (if it is whole and may
    move) and appended to last frame's lists when it shows again, from
    where it is copied like any drawing that moved; in between it costs
    nothing. A window keeps at most 24,000 primitives, hitboxes and
    listeners so and drops the ones parked longest ago, which are drawn
    anew as before: memory does not grow with the content's length.

  | stress bench (15k nodes), scroll frame (p95) | before | now |
  | --- | --- | --- |
  | scale 1, 40 px steps | 4.0–4.1 ms (4.5–4.7) | 3.0–3.4 ms (4.8) |
  | scale 1, 40.5 px steps | 17.7–21.2 ms (21.4–32.6) | 3.2–3.3 ms (4.8–5.0) |
  | scale 1, 13.3 px steps | 16.9–19.8 ms (21.3–21.4) | 2.6–2.8 ms (3.1–3.5) |
  | scale 1.5, 40 px steps | 17.4–20.2 ms (21.1–21.2) | 3.1–3.3 ms (4.7–4.9) |
  | scale 1.5, 40.5 px steps | 17.1–17.5 ms (20.7–21.1) | 3.1–3.2 ms (4.9) |
  | scale 1.5, 13.3 px steps | 16.5–20.5 ms (19.9–35.5) | 2.8–3.0 ms (3.5–4.3) |
  | scale 2, 40 px steps | 4.1–4.3 ms (4.8) | 3.1–3.2 ms (4.5–4.7) |
  | scale 2, 40.5 px steps | 3.5–4.1 ms (4.6–5.0) | 3.0–3.1 ms (4.8–4.9) |
  | scale 2, 13.3 px steps | 16.5–20.0 ms (20.8–21.3) | 2.8–3.1 ms (3.2–3.6) |

  A step is one wheel turn a frame, down and back up (24 each way in the
  full run, scale 1 and 40 px; 16 in the others); 40 px is 60 device pixels at 1.5, and
  40.5 px is 81 at 2, which the host before already moved. The other
  scenarios are what they were (select 2.5 → 2.7–2.8, type 1.7 → 1.7–1.8, hover
  2.1–2.6 → 2.6–2.9, grow 3.9 → 3.7–4.2, grow in the scroll view 4.1–4.2 → 4.3–4.4, select
  there 3.0 → 3.1–3.2 ms a frame, before → now), and so is the example
  browser's scrolled frame (1.5–1.6 → 1.0–1.7, p95 1.9–2.0 either way ms). Resident memory: 238–256 → 239–240 MB
  idle, and 332 → 332–333 MB after the whole run, when the rows that scrolled
  out are parked (the budget's worst case is about 3 MB).

  A scrolled frame is now 4 to 5 ms when a row shows for the first time
  (it is built: its first drawing, made out of view, has nothing in it)
  and about 3 ms otherwise, also when a row comes back: nothing is built
  for it. What is left is the scroll view's own content, drawn at its own
  level every scrolled frame, and copying the rows that come in clipped
  primitive by primitive.

  Checks. The GPUI fork's tests (`retained/tests/`) compare moved frames
  with drawing everything at 1, 1.25, 1.5, 1.75, 2, 3 and 1.1, with and
  without snapping, wheel steps of 0.3 px adding up, and rows scrolled out
  and back with room for all, some and none of their drawings (what was
  dropped is built again; nothing else is). `layout-check.tsx` (`scroll`,
  `grid`, `browser`, with `--scene`): this host with
  `MIRIN_METAL_SCROLL_SNAP=0` draws what the host before did at every
  step; with snapping, at every step but the two where the view sits half
  a pixel in (the rows are 0.5 px further up); and what it draws is the
  same with `MIRIN_METAL_RETAIN=0`. `layout-check.tsx scroll-fractional`
  (steps of 40.5, 13.3 and 0.3 px, the ends, presses and pointer moves by
  window coordinates) draws the same with retention and without at 1 and
  at 1.5, to the bit. At 1.5 the bounds the layout map reports for a
  copied subtree's nodes differ from a fresh layout in the seventh digit
  (it moves them by a logical distance, `sim.rs`): `--bounds-digits=3`
  compares them to that.

  Resize (`bench/stress.tsx`'s `resize`: the window 100 px narrower and
  back, the rows in the scroll view): 15.8–20.8 → 19.9–20.4 ms a frame at 15k nodes,
  before and now. From a profile: taffy 28% (each of the 100 rows is a
  flex container whose width changed; its 25 cards answer from their
  caches, but the flex algorithm runs for every row), and every row is
  built again onto its kept layout, the 83 out of view too (a subtree
  whose size changed is drawn to learn how far it reaches before it can
  be left out): building them 23%, their prepaint 14%, their paint 15%.
  Within those, 13% is looking up the retained state of each of the 2,500
  cards three times a frame, by its whole element id path. One of the
  three went (a card left out is no longer looked up at paint); the rest
  is the next entry's.

- Resize (2026-11-11; release host, `bench/stress.tsx` in
  `packages/metal`, `host-r3` and this one back to back on a nested
  dashi-comp, four runs each, medians and ranges of the three the machine
  was quiet for; the resize scenario's 12 widths, 100 px apart, with the
  rows in the scroll view). A resize frame cost what a frame that drew
  every row did: each of the 100 rows was drawn again onto its kept
  layout, the 83 out of view too, and taffy measured every card twice.
  Three changes, in the forks (`forks/gpui/MIRIN.md`, `forks/taffy/MIRIN.md`):

  - *A subtree only resized is left out while nothing of it shows*
    (`Plan::SkipResized`). Taffy now says whether a layout changed
    anything below a node (`below_changed_since`: the box or place of a
    node under it), apart from its own box. A row stretched to the new
    width, its cards where they were, changed nothing below its root: what
    it draws reaches as far past its root's edges as before, so its last
    extent, grown right and down by what the root grew, says whether any
    of it shows. One nothing of which shows is left out without being
    drawn, and its old drawing (no longer what it would draw) is dropped:
    it is drawn when it shows. The nodes inside are where they were, so
    the layout map's bounds for them (and the accessibility tree's) stay
    right while it is out of view: `layout-check.tsx` now resizes the
    window in its `grid`, `scroll` and `browser` runs and compares every
    node's bounds, out of view too.
  - *Taffy keeps a definite constraint apart from max-content.* Its cache
    put a node's size under a definite height and under max-content in one
    slot. A card in a row is asked both ways in one layout (under
    max-content while the column sizes the row, under the row's height
    while the row places it), so each evicted the other and every layout
    measured all 2,500 cards twice: 5,361 flex runs a resize where 367 now
    run (the rows themselves, whose width changed). Two more slots keep
    both; what the cache answers is unchanged. Laying the bench's tree out
    alone at a new width (taffy on its own, no GPUI): 2.4 → 1.1 ms.
  - *An element id path holds 16 ids, not 32.* Every element state is
    keyed by its whole id path, moved by value into the frame's maps:
    32 `ElementId`s inline made each key 1.3 KB, copied on each of the three
    lookups a retained subtree drawn makes a frame. The bench's deepest
    path is 8 (only views that interact or are retained have ids); a deeper
    one spills to the heap.

  | stress bench (15k nodes) | `host-r3` | now |
  | --- | --- | --- |
  | resize: frame (p95) | 21.7–22.3 ms (24.5–26.2) | 6.7–8.4 ms (7.7–10.3) |
  | resize: host CPU a resize | 24.2–25.0 ms | 10.0–10.8 ms |
  | resize: rows drawn again / left out a frame | 101 (and 2,075 cards left out one by one) / 0 | 18 / 83 |
  | resize: accessibility a resize | 0.1 ms, nothing handed over | the same |
  | select / type / hover | 2.0–2.2 / 1.3 / 2.3–2.5 ms | 1.8–2.4 / 1.1–1.7 / 2.2–3.0 ms |
  | grow / in the scroll view / select there | 3.5–3.6 / 3.5–3.8 / 2.4–2.5 ms | 3.5–3.7 / 3.6–4.7 / 2.1–3.0 ms |
  | scroll, 40 px steps (p95) | 2.6–2.8 ms (4.0–4.4) | 2.6–3.5 ms (4.3–5.1) |
  | RSS idle / after the scroll view's scenarios | 252–260 / 339–340 MB | 219–232 / 312 MB |
  | example browser: full frame / scroll frame (p95) | 0.7 / 1.0 ms (1.6) | 0.8 / 1.1 ms (1.3) |
  | example browser: resized by the app to 900 px and back: first frame, accessibility | 0.9 ms, 0.1 ms (1 node handed over) | the same |

  Step by step, each back to back with the host before it: leaving the
  resized rows out took a resize frame from 20.6 to 12.4 ms, the cache
  slots to 7.2–7.9, the shorter id paths 7.0–8.2 → 6.6–6.8 (with 8
  inline; 16 landed). What is left of a resize frame (a profile): taffy a
  third (each of the 100 rows runs its flex algorithm four times, three
  sizings and its layout, its cards answering from their caches; rounding
  what they wrote), drawing the 18 rows in view onto their kept layout,
  copying their 425 cards (their mask changed with the scroll view's
  width, so each primitive is masked again), and the retained subtrees'
  state lookups (a tenth).

  `bench/native.tsx`'s maximize/restore (about 800 ms to a settled frame)
  is neither resize cost nor an animation: in a nested dashi-comp the
  window is never resized by it (`frames at a new size` is 0 for every
  host: every frame of the run is 1280×800), and the time is when the
  last of the frames the nested compositor paces a second apart came
  inside the bench's 800 ms. The bench now also resizes the window from
  the app (`setSize`, which the nested compositor honors), across the
  example browser's breakpoint: 0.9 ms to the first frame at the new width.

  Memory. Resident memory does not grow over resizes (the same after each
  of 120). The bench's 240 → 340 MB is the switch to the scroll view
  (a new tree of 15k nodes built while the old one is alive for a frame),
  and was a high-water mark, not a leak: after it, the allocator held
  about 100 MB freed but not given back (glibc's arenas, between live
  allocations; trimming them after such a frame gave back 15 MB), taffy's
  node slot map had doubled to 79 MB for the two trees of that frame (it
  never shrinks), and GPUI's element arena, the frame's lists and the
  layout map's tables had grown to their largest. Switching back and
  forth five times (`--switches=5`) took it from 339 to 404 MB, less each
  time (+43, then +0 to +10; now 312 → 373 MB, alike). One thing did
  grow for good: what each id'd view's subtree was when last walked
  (`retain.rs`), which a patch updates only for what it changed, so the
  views a patch removed stayed for the window's life (19 new ids a patch
  in a list of fresh rows: 3,800 after 200 patches). They now go once
  twice as many are kept as after the last time. The layout map keeps
  nodes no longer drawn until its next prune, every 64 frames: a burst of
  removals stays that long.

- Resize, round 5 (2026-11-11; release host, `bench/stress.tsx --only=resize
  --resizes=60` in `packages/metal`, `host-r4` and this one back to
  back on a nested dashi-comp, three runs each, medians and ranges of the
  runs the machine was quiet for). What round 4 left of a resize frame:
  taffy a third (each row ran its flex algorithm four times), the 17 rows
  in view and the list around them built again onto their kept layout,
  their 425 cards copied under the scroll view's new mask, and the state
  lookups those draws make. Three changes, in the forks
  (`forks/gpui/MIRIN.md`, `forks/taffy/MIRIN.md`):

  - *A row's result holds at another width* (`compute_stretch_bound`,
    `Cache::get_stretched` in the taffy fork). A row on one line whose
    items are placed from its start, none of which grows, with no
    percentage, auto margin or absolutely positioned child in it, lays its
    items out the same at any known width above the sum of their
    hypothetical sizes, gaps, padding and border: the flex grow factor is
    used and nothing grows, so each item keeps its hypothetical size, which
    the width does not enter (a content-based basis is measured under
    max-content). Under a definite available width with none known it takes
    its content's width, whatever that space. The flex algorithm says so
    with its result and the cache keeps it; a query at another width answers
    from the entry for the same query, its width replaced, and the items are
    not laid out again (they are where that entry left them, so nothing in
    them is rounded again either). A row whose items must shrink, grow, or
    sit from its end or center runs as before. Randomized trees (rows of
    every kind: wrapping, reversed, centered, growing and shrinking items,
    percentages, auto margins, absolute children, text that wraps) laid out
    across 19 widths, kept and from nothing, compare exactly, rounded and
    not (`tree::taffy_tree::stretch_tests`); dropping any one of the
    conditions fails it.
  - *A retained subtree whose root draws nothing from its size keeps its
    drawing when only its root is resized* (`Retained::stretchable`).
    mirin-metal says so for a view with no background, border, shadow,
    clip or hitbox (`render::draws_nothing_of_its_size`): what it draws is
    its children's, which taffy says did not change (`below_changed_since`).
    Its drawing is then taken as of the new layout and copied (under the
    scroll view's new mask) or left out and parked as if its size had not
    changed, so the rows in view are copied, not built again with their
    cards, and the ones out of view keep their parked drawings. A row the
    view clips is still drawn again (its cards are each moved on their own);
    one that draws a background or border is too.
  - *A window records the entities it drew only where that changed*
    (`App::record_entities_accessed`): every frame took each entity it drew
    out of the map of windows to invalidate and put it back (0.6 ms of a
    frame with the bench's 2,600 retained subtrees, each its own entity, in
    every scenario that draws them).

  | stress bench (15k nodes) | `host-r4` | now |
  | --- | --- | --- |
  | resize: frame (p95) | 8.2–8.4 ms (8.9–11.3) | 2.3–2.4 ms (3.0–3.6) |
  | resize: host CPU a resize | 10.5–10.8 ms | 4.0–4.2 ms |
  | resize: accessibility a resize | 0.1 ms, 1 handed over | the same |
  | resize: rows in view built again / copied, and left out, a frame (the trace's retained counts) | 17 (their 425 cards copied) / 0, 83 | 1 (the one the view clips; its 25 cards copied) / 16, 83 |
  | select / type / hover | 2.0 / 1.2 / 2.2 ms | 2.0 / 1.2 / 2.2–2.3 ms |
  | grow / in the scroll view / select there | 3.4–3.5 / 3.7–4.2 / 2.3 ms | 2.8–3.3 / 3.6–3.8 / 2.4 ms |
  | scroll, 40 px steps (p95); across | 2.5–2.7 ms (3.9–4.3); 2.6–3.3 ms | 2.5–2.6 ms (3.8–4.1); 2.5–2.6 ms |
  | RSS idle / after the resizes | 203–204 / 307–313 MB | 203–205 / 310–315 MB |
  | example browser (`native.tsx`): full frame / scroll frame / click to frame / setSize to first frame | 0.6–0.7 / 0.9–1.0 / 9.1–9.2 / 0.8 ms | 0.5–0.6 / 0.8–0.9 / 9.1–9.5 / 0.9 ms |

  Every taffy cache entry keeps its bound: about 100 bytes a node more,
  3 MB of the bench's 30,000 nodes (two trees: the grid's and the scroll
  view's).

  Step by step (each back to back with `host-r4`): the stretchable rows
  and the entities took a resize frame from 8.2–8.4 to 5.4–6.0 ms; the
  rows taffy answers from another width to 2.3–2.4 (working out a copied
  drawing's masks once a run of primitives, not three times a primitive,
  did not measure: 2.3–2.4 ms either way; left out). What is left of a
  resize frame (a profile): copying the rows in view primitive by primitive under the
  scroll view's new mask (15%), building again the list that holds the
  rows (its rows changed size, so it is drawn anew: the 100 rows' state
  looked up, 83 left out, 16 copied) and the row the view clips (a
  quarter), the accessibility tree's refresh (11%), and taffy's flex
  algorithm for the columns above the rows (10%).

- Text across, lists as one, other scale factors (2026-11-11, round 4;
  release host, `bench/stress.tsx` and metal-ui's `bench/native.tsx`,
  medians of two runs each of `host-r3` built with only the simulation's
  `dx` added and this one, back to back on a nested dashi-comp). A
  drawing with text was never moved across: a glyph took its pixel and
  one of its four subpixel positions from its own place in the window
  (the line's origin there plus every advance before it, each sum
  rounded where it landed), so the same line a whole number of device
  pixels away could round to another variant, and a horizontal scroll
  drew every row in view again. A virtualized list's rows were in no
  group, so its scroll handed AccessKit every row in view. At 1.1 or 1.2
  a card was never moved at all. Changes (`forks/gpui/MIRIN.md`):

  - *A glyph is placed from its line* (`Window::paint_line_glyph`). The
    line's device position is settled on the grid and split into whole
    pixels and a fraction; the glyph's distance from the line (summed
    from zero) is added to the fraction alone. A whole-pixel move then
    changes the whole pixels and nothing else, so a subtree with text
    moves across as it does down. Where a glyph lands is the same to a
    few float steps: a glyph within them of a quarter pixel may take the
    variant next to the one it had, a sixteenth of a pixel over. In the
    checks below that compare the drawing with `host-r3`'s, three glyphs
    did, in the example browser (one of about 300 in a frame); none in
    the grid, the scroll view or `scroll-fractional`.
  - *Distances snapped onto the grid where scaling is not exact.* A
    border is drawn four times, each in a band as deep as the border or
    the corners; a shadow sits its offset and spread from its box. At 1.1
    a 6 px band ends 6.6 device pixels in, which is on no grid, so every
    card was drawn again each scrolled frame. The band depths snap up to
    the next eighth of a device pixel (6.6 → 6.625: the quad has no
    background, so a deeper band shows nothing more), a shadow's offset
    and spread to the nearest (1.1 → 1.125: a blurred shadow 0.025 device
    pixels lower). At a power of two, and at 1.25, 1.5, 1.75 or 3 (where
    they are on the grid already), nothing changes.
  - *A list's rows are one group.* GPUI's list says where it paints its
    content before it prepaints its rows (`List::on_content_origin`), and
    mirin-metal keeps the rows in that group, as a scroll view's content
    (section 4, "Bounds"): a scroll is one frame's transform.
  - *A scroll view's children have bounds* (section 4).
  - *A copied subtree's nodes move on the grid* (`layout/state.rs`): at
    1.5 the layout map moved them by a logical distance, which differed
    from laying them out there in the seventh digit; it now moves them as
    GPUI places them (device grid points, one division), to the bit.
  - *Hover and rows put aside* (a bug found scrolling across and back): a
    row parked while hovered came back showing its hover where the
    pointer no longer was, and one parked unhovered came back without it
    where the pointer had moved meanwhile. A drawing the pointer is over
    is no longer parked, and one that comes back under the pointer is
    drawn again.

  | stress bench (15k nodes) | host-r3 | now |
  | --- | --- | --- |
  | across, 40 px steps (`hscroll`): frame (p95) / host CPU a step | 15.0–15.5 ms (18.2–19.4) / 18.3–19.6 ms | 3.4–3.7 ms (4.8–4.9) / 5.6–5.8 ms |
  | across at 1.25 (`MIRIN_METAL_SCALE`), cards with a shadow (`--shadow`) | 17.1–19.4 ms (21.3–21.5) / 21.5–22.5 ms | 3.7–4.0 ms (5.0–8.3) / 6.5–7.3 ms |
  | down at 1.1, cards with a shadow | 18.7–20.0 ms (23.8–25.1) / 22.7–24.4 ms | 3.7–3.9 ms (5.1–5.3) / 5.8 ms |
  | across at 1.1, cards with a shadow | 19.4 ms (20.9–21.2) / 22.3–23.1 ms | 3.6–3.9 ms (5.3–6.1) / 6.0–6.3 ms |
  | down at 1.25, cards with a shadow | 3.9–4.0 ms (5.6–6.3) / 6.0–6.3 ms | 4.0–4.1 ms (5.7–9.7) / 6.3–6.9 ms |
  | down, 40 px steps (`scroll`) | 3.4–3.5 ms (4.4–4.9) / 5.0–5.4 ms | 3.4–3.5 ms (5.0–5.1) / 5.6–5.8 ms |
  | select / type / hover / grow / grow and select in the scroll view, frame | 2.8–4.3 / 1.8 / 2.7–3.0 / 4.0–4.1 / 4.1–4.7 / 3.0–3.4 ms | 2.9–3.0 / 1.9 / 2.8 / 3.9–4.2 / 3.9–4.5 / 3.1–3.2 ms |
  | resize, frame | 16.0–16.7 ms | 16.3–16.8 ms |

  | example browser (`bench/native.tsx`), its list scrolled | host-r3 | now |
  | --- | --- | --- |
  | accessibility nodes made / handed over per scrolled frame | 1 / 18 | 1 / 3 |
  | accessibility per scrolled frame | 0.1–0.2 ms | 0.1 ms |
  | scroll frame (p95) | 1.6–1.8 ms (2.4–2.7) | 1.7–1.8 ms (2.0–2.6) |
  | host CPU per scroll step | 3.0–3.3 ms | 2.8–3.3 ms |
  | at 1.1: handed over / scroll frame (p95) / host CPU a step | 19 / 1.9–2.0 ms (2.8) / 3.3 ms | 8 / 1.8–1.9 ms (2.3–3.0) / 2.8–3.3 ms |

  The stress bench's new `hscroll` scenario is the same 2,500 cards in
  columns of twelve, side by side in a view that scrolls across
  (`overflow: "scroll-x"`); the simulation's `scroll` takes a `dx`. A
  scrolled frame across is now what one down is: the columns that come
  in, and copies. The list's three nodes handed over a frame are its
  frame and the rows that come and go; at 1.1 the rows' places in the
  list differ in their last digits from frame to frame (the list adds
  its rows' heights up from where it paints the first), so a few more
  are placed again. The scroll frame is the same with the list as one
  group (the median of four runs each: 1.7 ms before, 1.75 now; one run
  of the four was 2.7 ms, with every other number in it slow too).

  Checks. GPUI fork tests: a glyph moved by whole device pixels lands on
  the same pixel and subpixel variant (and placed the old way, it does
  not always); rows with text scrolled across at 1, 1.1, 1.25, 1.5, 2
  and 3, and rows with a rounded border at 1.1, 1.2, 1.25, 1.5 and 2,
  draw what drawing everything does and are moved; the hovered row
  above. A scene's description can now say each glyph's subpixel
  variant (`MIRIN_METAL_TRACE_SCENE_GLYPHS=1`; the atlas tile it leaves
  out hid it, so a moved glyph on the wrong variant passed every check),
  which the retained tests always use. `layout-check.tsx` has an `across`
  app (the cards in columns scrolled across by whole and half pixels,
  under centered and right-aligned captions, with a strip before them
  that widens, presses and pointer moves). With `--scene`, the glyphs'
  variants and `MIRIN_METAL_RETAIN=0` on one side, this host draws the
  same to the bit with retained subtrees and without on `across` (at 1,
  1.5 and 1.1), `grid`, `browser`, `scroll` and `scroll-fractional` (at
  1 and 1.5), and the bounds are the same at 1.5 without
  `--bounds-digits` (the layout map change above). Against `host-r3`:
  `grid` identical; `scroll` and `scroll-fractional` draw the same at
  every step, and differ only in the two children of the scroll view
  having bounds; `browser` the same, with the content's child in its
  scroll view having bounds (and, once a search leaves the list short
  enough not to be virtualized, its rows), and the three glyphs above.
  `bench/a11y/extents.tsx` (which now also scrolls a virtualized list of
  pressable rows) reads the same AT-SPI tree from both hosts at every
  step but for the scroll view's children, which now have extents where
  they had none: the list's rows have the same extents with the list as
  one frame as each on its own. `MIRIN_METAL_ACCESS_CHECK=1` on the
  whole stress bench: no complaint. A scroll and a scroll across send no
  `object:bounds-changed` (`bench/a11y/signals.sh`).

  Evaluated and not done: keeping a row first drawn out of view. A
  subtree drawn anew draws only what lies within 256 px of its mask, so
  a row far out of view is drawn empty, and is drawn again onto its
  kept layout when it first shows: on the stress bench's scroll, a frame
  in which a row first shows (29 subtrees redrawn: the row, its cards,
  the content around them) takes 4.8 ms (median), the others 3.3 ms. Drawing such rows whole
  when they are first built would move that cost to the first frame,
  which builds every row already (160–210 ms at this size), and the
  drawings would fill the window's parking budget (24,000 primitives,
  about the 2,500 cards' whole drawing).

- The accessibility adapter's thread (2026-11-12, round 6; release host,
  `host-r5` and this one back to back, two runs each, medians; the
  session has accessibility on, as the benches run). Round 5's resize
  profiles put AccessKit's thread at 35–56% of all samples, in
  `previous_filtered_sibling` and `is_hidden`. Measured per thread (the
  thread is now named `accesskit`, and `bench/stress.tsx` reports its
  part of each scenario's CPU), none of that is per update: select,
  type, hover, grow, scroll, resize and hscroll take 0.0–0.5 ms of that
  thread's CPU an update, within the 10 ms ticks' noise, before and after.
  It was the switch of the cards into the scroll view, which the
  profiles' window took in: every card's node is removed and made anew,
  and the thread sent an `AddAccessible` for each with the node's place
  among its parent's filtered children, counted by walking the siblings
  before it and running the filter at each step: O(n²) for 2500 cards
  under one parent, 77% of the thread's samples. On a loaded machine
  the burst ran past the 2.5 s the bench waits, into the next
  scenario's CPU (a base run measured scroll at 17.9 ms a step, 10.2 of
  them the adapter's, and hscroll at 20.8, 14.0 the adapter's).

  | stress bench (7604 accessibility nodes) | before | after |
  | --- | --- | --- |
  | switch to the scroll view: the adapter thread's CPU | 870 ms (570–1710 under load) | 150–230 ms (400 under load) |
  | the same, on the window's thread (the tree, and AccessKit taking it) | 35–50 ms | 37–52 ms (noise) |
  | per update, every scenario: host CPU / the adapter's part | 3.0–6.7 / 0.0–0.5 ms | the same |
  | accessibility's RSS (on minus off), first tree | 22 MB | 18–19 MB |
  | the same, after the tree is replaced whole (switches, heap trimmed) | 37–40 MB | 31–34 MB |
  | stand-alone, 7600 nodes: `AddAccessible` for a replaced grid / AccessKit's tree / a root with 2500 children changed | 350 ms / 6.0 MB / 2.0–2.6 ms | 13 ms / 2.4 MB / 0.7 ms |

  What changed (`forks/accesskit_atspi_common/MIRIN.md`,
  `forks/accesskit_consumer/MIRIN.md`, both new forks):
  - *A node's place among its siblings is looked up.* Past 16 siblings
    before it, the parent's filtered children are listed once for each
    state of the tree (a generation each write of it moves) and the place
    is found in the list; `GetIndexInParent` the same. What remains of a
    switch on the thread is D-Bus: registering and dropping each node's
    objects and serializing about 27,000 signals.
  - *A parent's children gained and lost are found through sets* when
    both lists are long, on the window's thread (a node with 2500
    filtered children that changes: 2.2–2.6 → 0.7 ms; Metal's stress
    bench changes no such node per update).
  - *AccessKit's two copies of the tree share each node's data*
    (`Arc<Node>`): its tree is kept as last reported and as the next
    update makes it, and every node was deep-copied into both.
  - *A bug in the consumer's sibling walks*, found by the random trees
    that check the places: after an empty container a hidden sibling was
    walked into and the walk ended there, so siblings after it were
    missing. Metal's trees never hold that pair (nothing in them is
    hidden or clips), so nothing it publishes changes.

  Checks: `bench/a11y/extents.tsx` gives the same 21 dumps, byte for
  byte, from `host-r5` and this host; `bench/a11y/signals.sh` over the
  whole stress bench counts the same signals of every kind (15,007
  `StateChanged`, 15,002 `RemoveAccessible`, 15,001 `AddAccessible`,
  10,006 `ChildrenChanged`, …); `MIRIN_METAL_ACCESS_CHECK=1` on the whole
  stress bench: no complaint; `layout-check` against `host-r5` (`grid`,
  `browser`, `scroll`, `scroll-fractional`) and against itself without
  retention: identical. The places, child counts and children events are
  checked against upstream's count on random trees changed at random
  (`forks/accesskit_atspi_common/src/sibling_index/tests.rs`).

  Evaluated and not done: sending `object:state-changed:defunct` only
  while something registered for it, as bounds changes are (a third of a
  switch's signals; at-spi2-atk sends only what is registered). Nothing
  per update is left on the adapter's thread to cut.

Open, on upstream GPUI (`docs/metal/gpui-next.md` section 6, "Round 5"):
retained subtrees there now move, are left out, park their drawings and
are built again onto their kept nodes, so grow, scroll and resize cost
4.4, 5.4 and 14.4 ms (host-r4: 3.5, 2.4 and 8.5) where round 4's upstream host drew everything that moved
(108–150 ms). Still not on upstream: moving a drawing whose own masks or
border strips the view's edge clipped (the fork's mask map; such rows are
built again onto their nodes as they come into view clipped), moves at
scale factors that are not powers of two (the fork's device grid),
element states carried as one entry and replayed primitives placed once
in the bounds tree (what a select or a keystroke still costs over the
fork), and text boxes lay out a pixel taller than on the fork (upstream
rounds a measured size up).

On upstream GPUI after round 6's next-platform lane (`docs/metal/gpui-next.md`,
"Round 6: the platform and text ports"): the session lock, Dashi's unified
title bar, a layer surface's screen by name and its stretched axis, the
file drag's icon and X11's least size are ported to `gpui_linux`, and
per-paragraph text sizes, `fit_to`, ink-end alignment, glyph variants in
scene traces, a list's content origin and glyphs placed from their line's
position to `gpui`; mirin-metal calls the same API for each on both builds.
The nested compositor showed the lock, the chrome and the layer surfaces as
`host-r5` does; the drag and two screens were not exercised there.

Round 6 on the upstream build (`docs/metal/gpui-next.md`, "Round 6: the
retention gaps"): a copied drawing goes into the bounds tree as one
(`insert_spanning`), element states live in their retained subtree, the
frame keeps every content mask as given so a drawing the view's edge
clipped moves (the mask map; upstream draws every border in strips under
masks of their own, so every card at a view's edge was drawn again), and
positions settle on the device grid at 1.25, 1.5 or 1.75. Also fixed: a
moved copy dropped a layer that ended up empty and so misplaced the
drawings inside it (what round 5's attempt to move clipped border strips
hit). Stress bench, upstream host against host-r5 (two runs each, medians):
select 2.4 / 2.6 ms, type 1.9 / 1.45, hover 2.35 / 2.25, grow 2.95 /
4.45, scroll 2.9 / 2.95, scroll across 3.05 / 2.95 (host-next-r5: 3.65,
3.5, 3.75, 4.25, 4.85, 4.65); at `MIRIN_METAL_SCALE=1.5` grow 3.2 and
scroll 2.9 ms where round 5's code drew every moved row again (13.4,
17.1). Open there: scrolling across at a fractional scale (12 ms at 1.5 before
next-platform placed glyphs from their line's position; to be measured
with both), a drawing with masks pushed inside moved at a
fractional scale, a keystroke and a select in a scroll view (0.5–0.7 ms
over host-r5), and resize.

Round 6 on upstream (`docs/metal/gpui-next.md`, "Round 6: layout as the
default build's, and resize"): the upstream build now lays out as this one
does (text at its line height's fraction, edges rounded as taffy 0.9 rounds
them, scroll offsets halves away from zero): `layout-check` against host-r5
gives the same bounds for every node of `grid`, `scroll` and
`scroll-fractional` at every step, and of `browser` but the card example
(taffy 0.9 makes that card 22 px shorter than its content, which then
overflows its bottom padding; 0.15 holds it). A resize there costs 4.4–4.6 ms
a frame (CPU 7.5), was 10.8–10.9 (CPU 14–15): taffy 0.15 answers a row at
another width from its cache, and rows that draw nothing of their size keep
their drawings (`Retained::stretchable`). host-r5: 2.0–2.4 ms.

Round 6's three upstream lanes together (`docs/metal/gpui-next.md`,
"Round 6: the three lanes together"):

- **How they combine.** Moves keep the device grid at 1.25, 1.5 and 1.75,
  the slack for fractional layouts (now at every scale), and scroll
  offsets snapped halves away from zero.
- **Correctness.** Retained drawings are the same as drawing afresh, at 1
  and at 1.5, for every layout-check app. Layouts match host-r5 but the
  card taffy 0.9 makes too short.
- **Speed at scale 1** (stress bench against host-r5, two runs each,
  medians): select 2.2 / 2.5 ms, type 1.85 / 1.65, hover 2.2 / 2.25,
  grow 1.8 / 3.8, scroll 3.0 / 2.75, scroll across 3.05 / 2.9, resize
  1.8 / 2.25. Select in a scroll view is the one slower case: 3.4 /
  2.55.
- **Speed at 1.5.** Scrolling across is 3.0 ms (12.1 before glyphs were
  placed from their line), grow 2.0 (host-r5: 6.5).

Open there: select in a scroll view, and step 7's checks of Dashi's apps
at other scale factors.

**metal-0.9 (2026-11-13): this work on what Dashi 0.8.0 shipped.** The
`metal-0.9` branch is `wave5-0.8` at `a79a137` with `metal-forks` merged;
0.8's six vendored-crate changes (URL breaks, baseline alignment, a card's
height at its least width, tab stops, continuous scroll, one-line slack)
are in `forks/gpui` and `forks/taffy`, and on the upstream build in
`forks/zed` or upstream's own (`docs/metal/gpui-next.md`, "metal-0.9").
Against the 0.8.0 RPM's host (`host-08`, driven by 0.9's driver, which
sends it whole trees as 0.8's does): `layout-check` lays `grid` out
identically; in `browser`, `scroll` and `scroll-fractional` every node both
hosts report is where host-08 puts it, but for metal-forks' own changes,
which host-r6 shows against host-08 to the same count: a scroll view's
children now have bounds (host-08 reports none for them), scroll content is
painted at whole device pixels (with `MIRIN_METAL_SCROLL_SNAP=0` and bounds
to three decimals no other node differs), and host-08 has no `move`
simulation command (the `heard` lines). Against host-r6 with `--scene`,
layouts and drawings are identical in all four apps. Stress bench, frame
(medians of two runs each, host-08 / metal-0.9 / its upstream build):
select 171 / 2.05 / 2.05 ms, type 174 / 1.05 / 1.55, hover 156 / 2.1 /
2.25, grow 158 / 3.2 / 1.75, scroll 156 / 2.3 / 2.8, resize 170 / 2.45 /
2.2; host CPU per select 221 / 4.5 / 4.75 ms; 1368 / 0.2 KB sent per
update; RSS idle 369 / 202 / 195 MB. The counter app's host: 78 / 59 MB
RSS, 35 / 15 threads, 69 / 14 MB of GPU memory, 288 / 33 ms to its first
frame.

The upstream build's footprint after round 5 (`docs/metal/gpui-next.md`,
"Round 5: a small app's footprint"): the counter's host 68 MB RSS, 32 MB
of GPU memory, 16 threads and 40 ms to its first content frame, where
host-r4 takes 58 MB, 14 MB, 15 and 34 ms (upstream as imported: 104 MB, 52
MB, 45 and ~95 ms); the example browser 74 MB and 47 MB of GPU memory
(host-r4: 65 and 29); the stress bench 230 MB idle (was 266). Open there:
the larger binary (+6 MB mapped), 2.5 MB more live heap, wgpu's 4 MiB
memory blocks and upstream's BGRA glyph atlas (+18 MB of GPU memory), and
GPUI's own accessibility adapter running beside mirin's (+2 MB and a
thread; keeping mirin's tree is recommended there).

Open: React work per update (the demo re-renders its whole list on select);
at a scale factor that is not a multiple of 1/8 (1.1, 1.2) what sits a
logical distance from its box other than a border's bands and a shadow
(an underline, a text's second line) keeps its subtree from moving; a
row drawn for the first time out of view is drawn again when it first
shows (evaluated above); a resize still copies the rows in view primitive
by primitive under the scroll view's new mask, and builds again what holds
the rows (the list, whose rows changed size) and any row that draws from
its own size (a background, a border) or that the view clips; a row whose
items grow, shrink or are placed from its end or center still runs its
flex algorithm at each width; a retained subtree's state is still looked
up by its whole id path, three times a frame it is drawn (a resize now
draws the list and its rows, not their cards). For the accessibility tree: nodes that each
move on their own (a reflow, a window resized) are handed over one by one,
about 5 µs a node on the window's thread (holding them until the content
settles needs the adapter to fetch what is held before it answers a
query: `Component`'s three geometry calls in the fork, waiting on the
window's thread); the tree a session with
accessibility on but nothing reading it still pays for once; a tree
replaced whole (a view switched) still costs the adapter's thread about
25 µs a node replaced in D-Bus work, and leaves accessibility's footprint
at 31–34 MB where the first tree took 18–19 (7604 nodes; constant over
further switches, so not a leak: likely what the burst leaves in the
heap, not measured further; round 6 above). For the
driver ("The driver at rest, its start, its fibers" above has what round 4
closed): an app that imports a path it makes at run time (the example
browser) is not bundled; `mirin-metal run` is a second Bun start (~5 ms);
React's own render and commit are most of an update (a stress-sized
re-render is 60–65% React; round 5, "The driver per update", took 16% of
its instructions off and has what is left: the wrapper fiber under every `View` and
`Text`, which only exporting them as host types removes, an owner's call);
a keyed swap is two moves on the wire, but React's commit still places
every row between (quadratic `getHostSibling`); and Bun's thread pool
(seven threads after a start from sources) and JavaScriptCore's warm-up
thread remain, idle.

### Footprint: what one small app costs

A desktop runs a host and a driver per app (section 0b), so the floor
multiplies. `bun bench/footprint.tsx [host] [--app=counter|scenes] [--runs=3]
[--env=K=V] [--unset=K] [--json] --visible` in `packages/metal` starts an
app as it really runs (a driver process, `demo/counter.tsx` or
`bench/scenes/index.tsx`, that spawns the host; the example browser's numbers
below were taken with `--app=browser`, metal-ui's shadcn example browser,
before it was removed) and
reports, per run and as medians: driver spawn to the host's `first content
frame painted` and the host's own share, the CPU each process used by then
(the host's with the children it waited for), and after a quiet spell the
host's and the driver's RSS, PSS, private dirty and anonymous memory
(`smaps_rollup`), their mappings by category and the largest by name
(`smaps`), the GPU memory of the host's DRM client (`fdinfo`: not in RSS, and
system memory on an integrated GPU), threads by name, and CPU and wakeups
over 5 s idle. With `MIRIN_METAL_TRACE=1` the host also traces its start
(`startup: …` lines: the text system, the GPU context, a window's renderer,
each font face loaded; the GPUI fork logs them on the `mirin::startup`
target).

Measured 2026-11-10 on a Ryzen laptop (24 threads, Radeon 890M, radv), the
release host of round 1 and this one back to back in a nested dashi-comp at
scale 1, medians of three runs:

| host process | counter (800×600) before | after | example browser (1440×900) before | after |
| --- | --- | --- | --- | --- |
| RSS | 76.2 MB | 58.9 MB | 89.4 MB | 65.5 MB |
| PSS | 43.9 MB | 26.6 MB | 56.9 MB | 33.0 MB |
| private dirty | 12.0 MB | 7.6 MB | 19.3 MB | 12.5 MB |
| GPU memory | 68.6 MB | 13.9 MB | 124.0 MB | 29.3 MB |
| threads | 35 | 15 | 35 | 15 |
| host start → first content frame | 53 ms | 33 ms | 79 ms | 51 ms |
| host CPU by then (10 ms ticks) | 50 ms | 30–40 ms | 70 ms | 60 ms |
| idle, per 5 s | 0.4 ms, 10 wakeups | 0.4 ms, 10 wakeups | 0.3 ms, 10 wakeups | 0.3 ms, 10 wakeups |

The driver (Bun) beside it, unchanged: 29 MB RSS, 12 MB PSS and 7 MB
anonymous for the counter; 71 MB, 48 MB and 40 MB for the example browser
(its 239 examples and their libraries); 190–220 ms of CPU before the
browser's first frame, where the host uses 60; and it is not idle: 6–44 ms
of CPU and 200–760 wakeups per 5 s, nearly all from JavaScriptCore's seven
heap helper threads. With `BUN_JSC_numberOfGCMarkers=1` in the driver's
environment it is: 1–3 ms and 20 wakeups per 5 s, 10–12 threads where it had
16–19, the same memory and the same start (collections mark on one thread,
which a small app's heap doesn't notice). The driver is the parent process,
so whatever launches the app sets it: `mirin-metal run` and `driverEnv()` do
(section 6), and "The driver" above has what the driver itself costs now.

Where it went, and what changed (fork changes in `forks/gpui/MIRIN.md` and
`forks/blade-graphics/MIRIN.md`):

- **GPU memory.** Blade's allocator used gpu-alloc's prototyping preset: a
  buddy allocator rounds each texture up to a power of two and grows by a
  chunk of twice that, so the 8.2 MiB multisampled path target of an 800×600
  window held 32 MiB. `forks/blade-graphics` (new) gives anything of 256 KiB
  or more its own allocation: 68 → 23.6 MB. The two window-sized textures
  paths are drawn through (20 bytes a pixel) are now made by the first frame
  that has a path and freed by the first without one; Metal draws no paths:
  → 13.8 MB, which is the swapchain's four images (7.7 MB), one 1 MiB glyph
  atlas, and the driver's own buffers.
- **Pipelines.** A window parsed the shaders (~4 ms) and built eight
  pipelines (~8 ms), and an opaque window did it twice, since its renderer
  started transparent and was reconfigured before the first frame. Pipelines
  now belong to the GPU context (one set per surface format and alpha mode,
  for every window of the process), each is built by the first frame that
  uses it, and a Wayland renderer starts with its window's transparency. A
  resident host's second window draws ~1 ms after its renderer exists
  (it used to build both sets again).
- **Fonts.** Asking for a family loaded all of its faces (74 of Noto Sans:
  15 MB of mapped files, 3.7 MB of heap, ~5 ms of the first frame). A face
  is now loaded when a text picks it. The scan of the system's fonts (7 ms)
  runs on a thread while the GPU context starts.
- **Threads.** GPUI's background pool was a thread per core (24); it is four.
- **The heap.** On glibc Linux the host checks every three seconds after
  a draw. When a whole interval passes without another draw it calls
  `malloc_trim` once in the background. This freed 0.5 MB after the
  counter's start and 1.7 MB after the browser's. Other targets skip
  the frame counter, timer and background task entirely. The
  [idle test](../crates/mirin-metal/src/window/idle_tests.rs) checks
  both the first frame and a redraw after a quiet spell. A deferred host,
  which draws nothing until it opens, trims once three seconds after its
  start (2026-12-30). Before the engine starts, the host also sets glibc to
  two arenas and a fixed 128 KB mmap threshold (`idle::shape_heap`; a
  `GLIBC_TUNABLES` with malloc settings wins). The race app's host then
  ends at 69.4 MB dirty, against 75.9, with no more instructions an action
  (no GPU, two rounds each).
- **The rest of the start.** The compose table (~2 ms) is read at the first
  key press. Where the session doesn't set `VK_LOADER_DRIVERS_SELECT`
  (Dashi's does), the probe of the Vulkan loader finding above cost 18 ms of
  every start (a child loads the driver); its yes is now kept in the runtime
  directory for the session (`mirin-metal-gpu-<driver>-<major>-<minor>`).

The counter's start now: 1–21 ms creating the GPU context (loading radv,
which links LLVM: 6–8 ms; enumerating devices: ~5 ms), ~3 ms the window's
surface and renderer, ~8 ms the first frame (4 ms of it parsing the shaders,
2 ms two pipelines), first content frame at 33 ms. Before: the font scan to
7 ms, the GPU context to 26, the renderer (pipelines) to 40, the pipelines
again and a wait to 49, a 13 ms first frame (5 of it the family's 74 faces)
to 62.

What remains in a counter's host, largest first, and what it would take:

| | MB | to cut it |
| --- | --- | --- |
| radv and LLVM mapped (shared between hosts) | 26.4, 2.5 of it private | a Mesa whose radv doesn't link LLVM (also 6 ms of each start) |
| the host binary mapped (shared between hosts) | 15.7, 0.7 private | a smaller binary (`opt-level = "s"`, LTO, panic = abort); not tried |
| GPU: swapchain | 7.7 (four images) | FIFO presentation needs three, but can block the main thread when the compositor holds its buffers; scales with the window's pixels |
| GPU: Mesa's buffers, the glyph atlas | ~6 | a 512² first atlas saves 0.75 MB, and costs larger apps draw calls |
| other libraries mapped (shared) | 7.7, 0.4 private | — |
| heap and arenas | 3.5 | `MALLOC_ARENA_MAX=1` saves 0.4 MB (1.5 MB in the browser) and makes the reader thread's parse and the window's frame share a lock |
| thread stacks | 0.5 | the reader's bridge thread could go (`run` taking an async channel) |

Not landed, with numbers: building the eight pipelines on threads (first
frame 6 ms sooner, 4 MB more in stacks and arenas); parsing the shaders on a
worker while the window opens (~4 ms sooner, a thread's stack and arena
more); `MALLOC_ARENA_MAX=1` (above); one path sample instead of four (16
bytes a pixel while paths show, and jagged paths); FIFO presentation (above).
For the driver: a production React build changed nothing in the counter's
memory; the heap helper threads are the one cheap win found (above).

Regression checks against round 1's host: `bench/layout-check.tsx` identical
on both apps; `grim` screenshots of eight examples, a resident host's second
window and a translucent layer surface identical pixel for pixel; the stress
bench's frame, apply and parse unchanged within noise over four rounds
(select frame 4.2–5.3 ms on both) and its RSS 265 → 249 MB.

## 5c. Who uses it: Dashi

Dashi, the Linux desktop of section 0b, is Metal's first and main consumer. Its
shell surfaces (menu bar, dock, launcher, notifications, lock screen) and its
apps (Activity Monitor, Software, Calculator, Notes, Calendar, a terminal, and
more) are React on `@mirinjs/metal`, each window drawn by a
`mirin-metal-host` process its driver spawns (`spawnNativeHost`). Dashi
imports only `@mirinjs/metal`, not `@mirinjs/metal-ui`. It depends on the
package by path (`"@mirinjs/metal": "file:../mirin/..."`, see section 6 on
sharing one React) and builds the host from this crate. Most of
the engine's changes against Zed (`forks/sumi/MIRIN.md`) came from Dashi's needs:
layer-shell and session-lock surfaces, the unified title bar on Dashi's
compositor, idle windows that stop drawing, text input only while a field
takes text, truncation and wrapping fixes, and scroll views that end where
their content does.

## 6. Run it

Build and check the crate (from `crates/mirin-metal`; Linux build deps in
section 4):

```sh
cargo build --release --bin mirin-metal-host
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                      # headless: GPUI's test platform, no display
```

A host to ship, such as a cloud image's, builds with
`RUSTFLAGS="-C link-arg=-Wl,-z,pack-relative-relocs" cargo build --locked
--profile dist --bin mirin-metal-host` (fat LTO, one codegen unit; ~4 min
on 24 cores against 1.4 for release). Without a GPU it was 30.8 to 24.6 MB
stripped and opened in 151 against 182–200 ms, with the same instructions
per action within the bench's noise (2026-12-30). `panic = "abort"` would
take 3 MB more but stays out: a native menu's event catches a panic
(`desktop/tray.rs`). For the edit loop, `CARGO_INCREMENTAL=1` rebuilds a
release host after a one-line change in 4.9 s against 15.7, and the host
it makes measured as fast.

The engine and the forks live at the repository root (`forks/sumi`, `forks/taffy-next`,
`forks/wgpu`, `forks/gpu-allocator`, `forks/accesskit_unix`,
`forks/accesskit_atspi_common`, `forks/accesskit_consumer`;
`forks/README.md` explains the upstream branches and `forks/sumi/README.md`
the engine). The engine tests need `dbus-daemon` for a private test bus
and a Vulkan driver for the atlas tests. Run them on Linux from its own
workspace (`cd forks/sumi && cargo test --locked --workspace --lib
--tests`, see `forks/sumi/README.md`), and CI's `metal` job runs
them; most of what mirin changed in the engine is tested through this
crate (`src/retain/gpui_tests.rs` and the render tests). The AccessKit adapter fork's tests build it alone with this crate's
lockfile (`cd ../../forks/accesskit_unix`, `cp
../../crates/mirin-metal/Cargo.lock .`,
`CARGO_TARGET_DIR=../../crates/mirin-metal/target/accesskit-alone cargo
test --lib`, `rm Cargo.lock`), and its AT-SPI layer's and consumer's the
same way (`atspi-alone`, `consumer-alone`; each fork's `MIRIN.md`).

**A build with no network.** `Cargo.lock` has git dependencies (wgpu and
six others) beside crates.io's, so a plain build fetches. Every release
carries `mirin-metal-<version>-source.tar.xz` (and its `.sha256`): this
crate, `forks/` and the license as the tag has them, every other
dependency in `crates/mirin-metal/vendor/` (`cargo vendor --locked`) and a `crates/mirin-metal/.cargo/config.toml`
that points cargo at them and sets `net.offline`. In it,

```sh
cd crates/mirin-metal
cargo build --release --locked --offline --bin mirin-metal-host
```

builds with an empty `CARGO_HOME` and no network (`BUILDING.md` in the
tarball says the same, with the build dependencies). `scripts/metal-source.ts
pack <directory>` makes it from the commit checked out and `verify
<tarball>` builds the host from it that way, in a network namespace with
no interface where the kernel allows one; the release workflow's
`metal-source` job runs both on a tag before it uploads. No
`rust-toolchain` file is in the tree (`pack` refuses one outside
`vendor/`): the build takes the Rust on the `PATH`, and nothing makes
rustup or a packager's cargo download another. A vendored crate's own
toolchain file is never read, since cargo is not started in its directory.

The TypeScript packages are checked with the rest of the repository
(`bun run fmt-lint`, `bun run typecheck`, `bun run test`, which runs
`@mirinjs/metal`'s and `@mirinjs/metal-ui`'s tests with the others); run one
package's by hand with `cd packages/metal && bun test` (or
`packages/metal-ui`).

Run a demo:

```sh
cd crates/mirin-metal && cargo build --bin mirin-metal-host
cd ../../packages/metal && bun demo/counter.tsx
```

Start an app's driver as a resident app wants it. The driver is the app's
own Bun process, and three things about it are decided before its first line
runs, so only what starts it can set them: `NODE_ENV=production` (Bun leaves
it unset, and React then runs its development build: the first render of
metal-ui's shadcn example browser, since removed, took twice the time and
CPU, and 10 MB more),
`BUN_JSC_numberOfGCMarkers=1` (JavaScriptCore marks on one thread, not
eight) and `BUN_GC_TIMER_DISABLE=1` (for half a minute after an app last did
something Bun collects once a second, each time waking the collector's
threads; with the timer off the driver collects once, two seconds after its
last commit, `lib/rest.ts`, and an app at rest wakes for nothing; section
5b, "The driver"). Nothing sets them behind an app's back. Three ways, each
the app's or its launcher's choice:

```sh
bunx mirin-metal run app.tsx          # @mirinjs/metal's bin: sets all three, then becomes `bun app.tsx` (or its bundle)
bunx mirin-metal run --dev app.tsx    # React's development build, always from the sources
NODE_ENV=production BUN_JSC_numberOfGCMarkers=1 BUN_GC_TIMER_DISABLE=1 bun app.tsx   # by hand, or in a desktop entry's Exec=env …
```

and a launcher that spawns apps itself (Dashi's shell) passes
`driverEnv()` from `@mirinjs/metal` as the child's environment
(`Bun.spawn([bun, "app.tsx"], { env: driverEnv() })`): the caller's
environment with those three set, and whatever it already says kept.
`mirin-metal run` replaces its own process with the app's (`execve`), so no
launcher stays behind; a `bunfig.toml` `define` of `process.env.NODE_ENV`
in the app's directory is a fourth way for that one variable.

`mirin-metal run` (not `--dev`, and with no bun flags before the entry)
also starts the app from a bundle of itself (`lib/bundle-cache.ts`): one
file `Bun.build` makes of the entry and everything it imports, with the
`NODE_ENV` it runs with defined in, kept in
`$XDG_CACHE_HOME/mirin-metal/bundles/` and keyed on the entry. It is used
while every file it was built from, and the `tsconfig.json`,
`jsconfig.json`, `bunfig.toml` and `package.json` above the entry, have the
size and modification time they had (a few hundred `stat`s, under a
millisecond); otherwise the app starts from its sources, as before, and a
process of its own builds the bundle again a second and a half later, for
the next start. So an edit is never slower to try, and the start after that
is the bundle's. Each module keeps its own `import.meta.url`, `dir`,
`path`, `dirname`, `filename` and `main`, and `__dirname` and
`__filename` (written in as the transpiler would define them, and checked
against it); an app that resolves a path at run time (an `import()` of a
path it makes, `require.resolve`, `import.meta.resolve`, a `Worker`) would
resolve it from the cache, so it is not bundled (as metal-ui's example
browser was not, which imported its examples by name), and that verdict is
kept as well.
`Bun.main` (and `process.argv[1]`) name the bundle; the arguments after it
are the app's, as before. `MIRIN_METAL_BUNDLE=0` always starts from the
sources. What it buys is in
section 5b. An app that ships can bundle the same way at build time.

The host reads `MIRIN_METAL_TITLE` and `MIRIN_METAL_SIZE=1280x820`.
`MIRIN_METAL_SURFACE=<json>` takes the same `SurfaceOptions` as
`spawnNativeHost(binary, { surface })`. On Wayland the default role,
`layer`, creates a panel or dock. Its options include `layer`, `anchor`,
`exclusiveZone`, `keyboard`, `margin` and `namespace`. The compositor must
support wlr-layer-shell. Use `{ role: "lock" }` for a session-lock surface.
Both roles accept an output name in `output` and an `opaque` flag. With
`opaque: true` unpainted areas are black. Otherwise they are transparent
(see "Text on Linux" in section 4).

`MIRIN_METAL_TITLEBAR=unified`
(`titleBar`) puts the app's toolbar in the title bar on Dashi and Windows (section 4,
"Unified title bar"). `MIRIN_METAL_APP_ID` (`appId`)
names the app to the compositor, which docks and taskbars group windows by;
`MIRIN_METAL_APP_NAME` (`appName`) names it to screen readers (section 4,
"Accessibility").
A `{"title":"…"}` stdin line retitles the window afterwards (`setTitle()` on the
transport): the compositor's title bar, the window switcher, and taskbars show
the new title (a terminal's running program and grid size).
`MIRIN_METAL_MIN_SIZE=274x436` (`minWidth` and `minHeight`, both or neither)
is the smallest the person can make the window: GPUI's `window_min_size`,
which Wayland sends as `xdg_toplevel.set_min_size`, so the compositor stops a
resize there. On macOS the host uses AppKit's `contentMinSize` and clamps
driver resize requests to that minimum too. For an app whose layout stops working below a size (Dashi's
Calculator); anything but `WxH` with both at least 1 is an error, and a
surface ignores it. A `{"size":{"width":W,"height":H}}` stdin line resizes the
window afterwards (`setSize()` on the transport), in logical px: an app
growing to show a sidebar and shrinking when it goes. The compositor has the
last word (a zoomed, tiled, or full-screen window keeps its size, and a later
configure may restore the size it chose). A maximized or full-screen window
is not resized at all: the size it goes back to moves by as much as the
request differs from its size now, so a sidebar shown while zoomed still has
its room once the window is restored (`forks/sumi/MIRIN.md`); the app learns the size it got from
the root's layout, as ever (the root fills the window, so its `onLayout`
reports the window's size on every change: a tile, an edge dragged, a zoom).
A `{"minSize":{"width":W,"height":H}}` line changes the least size afterwards
(`setMinSize()` on the transport; GPUI's `Window::set_window_min_size`,
`forks/sumi/MIRIN.md`): an app that needs more room while it shows more
(Calculator's tape beside its keypad). It doesn't resize the window; send a
size too (the host applies the least size first). A host from before either
refuses the line on stderr and ignores the variable.
A `{"exclusiveZone":N}` line moves a layer surface's exclusive zone while it
is open (`setExclusiveZone()` on the transport; sumi's
`Window::set_exclusive_zone`, which commits at once), in whole logical px, -1
or more: a panel whose row grew, as Dashi's menu bar does when its words grow
with the person's text size. Send the new size with it: the host applies the
size first and the zone after, so the new height and the zone reach the
compositor in one commit and windows move out of the panel's way as it grows
(a turn's window commands, in order: least size, size, zone; `drive.rs`). A
zone sent before the window opens waits for it, in order. A window that is no
layer surface has no zone and ignores it. A host that takes it says
`"exclusiveZone":true` in its `protocol` event (`MIRIN_METAL_EXCLUSIVE_ZONE`
in the binary); one from before refuses the line on stderr and keeps the zone
it opened with, so a driver that needs the zone moved reopens the surface
there.
`MIRIN_METAL_TEXT=subpixel` (`textAntialiasing`) asks for subpixel text where
the host draws grays by default; it is read as the host starts and nothing
changes it after (section 4, "Text on Linux").
`MIRIN_METAL_CLOSE=ask` (`askToClose`) lets the app answer a close from outside
itself: when the compositor asks the window to close (`xdg_toplevel.close`: its
close control, a shell's close, quit, or logout), the window stays and the host
writes `{"type":"close-request","nodeId":"root"}`. The app closes by ending the
host (`close()` on the transport), at once when it has nothing to lose, or
after it asked (unsaved changes, a running job); keeping the window is not
answering. The default, `now` (or unset), closes at once as before, and a host
from before it ignores the variable and closes at once too. Windows only: a
surface or a deferred host closes as it always has. A hung app stays closable
by the shell's force path (ending the process), not by the host.
On macOS a Dock reopen raises the single window after minimization. Closing
that window ends its host and signals the driver. Sumi drops queued focus
changes when the window closes. A deferred host continues
to use its own hide and reopen commands. The native window controls test
also presses the real close button when `MIRIN_METAL_TEST_AX=1` is set.
That test needs Swift and a terminal trusted for Accessibility. It targets
only the host it starts.
`MIRIN_METAL_CAPABILITIES=shell.toplevels` (`capabilities`) makes the host follow
every window over wlr-foreign-toplevel-management on a second Wayland connection
(`src/toplevels.rs`): it writes `{"type":"toplevel","toplevel":{...}}` and
`{"type":"toplevel-closed","id":N}` lines, and `{"toplevel":{"id":N,"action":"activate"}}`
on stdin activates, minimizes, maximizes, or closes a window (`onToplevel` and
`toplevel()` on the transport). Unknown capabilities fail at startup. `MIRIN_METAL_DEFERRED=1`
(`deferred: true`) starts the host with no window: GPUI, its GPU context, and
the fonts load at once, and the window opens when a
`{"open":{"title":…,"appId":…,"width":…,"height":…,"surface":{…},"titleBar":…}}`
line arrives (`open()` on the transport), so a shell can keep one warm and show
a menu or sheet without the seconds a new host takes to start. A deferred host
is also resident: `{"hide":true}` (`hide()`) closes its window but keeps the
process, the GPU context, the fonts, and the newest tree (trees sent while it
is hidden are kept, newest wins; title lines and simulated input are dropped,
the next open names the window), and the next `open` line opens it again
drawing that tree on its first frame, as often as the driver likes, with no
wait between them: a hide in the turn of the open (before the compositor
configured the surface or a frame was drawn) and an open in the turn of the
hide are both fine, on a layer surface and on a window. Every open makes a
new `wl_surface` with a new wgpu surface on the host's one device, and a
hide drops both before the next line is read, so nothing of the old window
is left for the new one to collide with. (The engine before sumi drew with
blade and lost its host to `ERROR_EXTENSION_NOT_PRESENT` and
`ERROR_NATIVE_WINDOW_IN_USE_KHR` there in Dashi's VM, which Dashi's capsule
waited 400 ms and 150 ms to avoid; with sumi, `bench/hide-race.ts` ran 800
rounds, 1,800 opens, on a layer surface and 200 on a window on a hardware
GPU, and 200 of each on llvmpipe, about 30 ms a round, with no host lost,
no open refused and no GPU error, and it is one of the gates.) A hide is
not a close: the host doesn't exit and `onClose` doesn't fire; closing the
window any other way (the person, the compositor) still ends the host. An
`open` while the window is shown, and a `hide` while it is hidden or on a host
that isn't deferred, are refused with a log line. A deferred host selects
`sumi::QuitMode::Explicit` in `drive.rs` to keep the event loop running
when the last window hides. The host exits on a real close. A host binary that does all this
names `MIRIN_METAL_RESIDENT` (the `RESIDENT_MARKER` const), as one that knows
deferred hosts names `MIRIN_METAL_DEFERRED`; a driver checks for it before it
hides, opens again, waits for `frame`, or sends `heightTransitionMs`
(Dashi's launcher stays resident this way). A consumer
that depends on `@mirinjs/metal` must share one React instance with it: a
`bun link` keeps the package's own `node_modules` (two Reacts, "Invalid hook
call"), so until it is published use `"@mirinjs/metal": "file:../path"`.

Or drive the host by hand:

```sh
echo '{"type":"view","props":{"fill":true,"center":true,"background":"#3b82f6"},"children":[{"type":"text","props":{"size":40,"color":"#ffffff"},"children":["mirin metal"]}]}' \
  | crates/mirin-metal/target/debug/mirin-metal-host
```

### Validate an engine change

`bench/gates.ts` in `packages/metal` runs the checks a change to
sumi, retained subtrees, layout or text has to pass. Run the full suite
on a Wayland session with Dashi available.

```sh
cd packages/metal
bun bench/gates.ts <host> --reference=<host before the change>
```

On a desktop such as macOS, add `--visible` for the portable subset. It
compares five layouts, scene digests and glyph variants against a recent
reference host, compares retention on and off at the display’s own scale,
and checks reopening, scrolling and focus. One check runs at a time by
default. Only the full suite exercises forced Wayland scales and layer
surfaces.

The full suite covers

- layouts, `<host>` against the reference: `layout-check.tsx` on `grid`,
  `scenes`, `scroll` and `scroll-fractional`;
- retained against `MIRIN_METAL_RETAIN=0` with `--scene`, at
  `MIRIN_METAL_SCALE` 1, 1.25 and 1.5: those four and `across`;
- a host kept warm opens its window again after a hide, twenty times
  (`reopen.ts`): every open after the first makes a new surface on the GPU
  context the first one made. A host whose context came from the one
  prepared as it connected once failed here ("failed to open window: Failed
  to create surface"), which is how Dashi's launcher did not appear;
- a host kept warm outlives a layer surface hidden as it opens and opened
  as it hides, forty rounds (`hide-race.ts`): `open` and `hide` in one
  write, a `hide` the moment the window opened (before its first frame),
  `hide` and `open` in one write with a frame on screen, and five of them
  in one write; after each the host has to open a window and draw it, and
  to have logged no error from its GPU layer;
- a scroll view and a long list tell their offset and take one
  (`bench/scroll-check.tsx`): the wheel, `scrollTo`, `scrollIntoView`, and
  rows whose props change between and with the scrolls, each against where
  the host painted the rows;
- the keyboard and the pointer's looks (`bench/focus-check.tsx`): `focus()`
  and `blur()` and the `onFocusChange` they make heard, Home and End in a
  group, Escape in a field and on a focused view, a screen reader's step,
  and a card's hovered and pressed looks and its text's hover color, each
  step's frame by its digest, drawn by a host that keeps subtrees as by one
  that draws them whole;
- a window and an opaque layer surface draw their text by subpixels when
  asked, any other surface in grays (`surface-text.ts`).

`scenes` (`bench/scenes/`) is the gates' own corpus, built from
`@mirinjs/metal` alone: a dozen dense screens (300 to 900 nodes each)
browsed from a sidebar of 84 entries that filters as you type. Between them
they have wrapped, cut (`numberOfLines`) and mixed-size text; nested flex
rows and columns that grow and shrink, with and without `minWidth: 0` (a
text in a shrinking row stops at its widest word); CSS grid with fixed,
`fr`, `minmax`, `min-content`, `max-content` and `auto` tracks and spans;
absolute boxes; a menu, a dialog over a scrim, toasts and a tooltip through
a portal with `occlude`; nested scroll views, across and down, and long
lists; borders per side, radii, shadow presets and spelled shadows;
images (PNG, WebP, an SVG file, cover and contain) and SVG markup; hover
backgrounds; a theme toggle; and a breakpoint at 1000 px where the shell
and every screen take another layout. `layout-check.tsx` shows each screen,
drives it (scrolls, typing, the overlays), scrolls the sidebar under a
resting pointer, toggles the theme, then narrows the window to 900 px,
shows seven screens there, types in the search, shows one it found, and
widens it again. It
replaced metal-ui's shadcn example browser (removed 2026-12; section 2b).
Before that went, both were run against a host with sumi's text min-content
rule reverted (`forks/sumi/crates/sumi/src/elements/text.rs`: min-content
the whole line, not the widest word). `browser` and `scenes` each failed
against it where `grid`, `scroll` and `scroll-fractional` passed (20 nodes
differed on one of the browser's 13 snapshots; 1,476, over 23 of the 44
snapshots of `scenes`: the first screen, cards, gallery, dashboard,
kanban, the overlays page and two of the narrow screens). A host decodes an image file off the frame and says nothing when
done, so `scenes` shows every file once at its own size, in a view that
hears its layout, and `layout-check.tsx` settles again until each has been
laid out at its size. After that a host draws those files from what it
decoded, in the frame that shows them.

24 checks, four at a time (`--jobs`), each in a nested compositor of its
own (`dashi-comp --backend winit --no-xwayland` on a private
`DASHI_COMP_SOCKET`; the headless compositors cannot present on every
machine). It prints a line a check and a summary, shows what a failed check
said, and exits non-zero on any difference; `--only=<text>` runs the checks
whose name has the text, `--logs=<dir>` keeps their output. Without
`--reference` it runs the 15 scene checks, the window's two, the scroll and
focus checks and the surface's text.

The checks wait for nothing but the host: `layout-check.tsx` gives its
hosts `MIRIN_METAL_CHECK=1` and after each step sends `settle`, lets React
finish what the host's events started, and asks again until a round
exchanges nothing (section 2, "Simulation" and "Check mode"). With
`--scene` it compares the frame each step settles into and, new with
`settle`, every frame drawn on the way there. So the set takes under a
minute where it took 55 with fixed waits (1.5 s a step, 3.5 s with
`--scene`, one check at a time under a lock), gives the same answer beside
a build or with the pointer over a check's window, and leaves no file
behind. A host with a moved drawing's quads left behind
(`Primitive::move_by`) fails 12 of the 15 scene checks, the ones the fixed
waits fail it on.

The reference has to take `settle` too (any host built from this point
on). One from before is driven with the fixed waits, and its window hears
the person's pointer: a `scroll` check against such a host fails on a hover
whenever the pointer rests where its window opens. `gates.ts` runs a failed
check against such a reference once more, alone, which helps against load
but not against a pointer that stays. Timing benches (`bench/native.tsx`,
`bench/stress.tsx`) are not part of the set and still run one at a time.

For checks and benchmarks, not for an app to set: `MIRIN_METAL_CHECK=1`
(check mode, section 2); `MIRIN_METAL_RETAIN=0`
draws every frame whole (no retained subtrees, section 5b);
and `MIRIN_METAL_SCALE=<factor>` draws at
that scale factor whatever the compositor says (Wayland, in the GPUI fork: the
surface is shown at its logical size through its viewport, so it is resampled,
not sharp), which is how the layout check and the stress bench run at 1.25,
1.5 or 2 on a display without fractional scaling. With `MIRIN_METAL_TRACE=1`
the host logs `scale factor N` when the scale it draws at changes.
