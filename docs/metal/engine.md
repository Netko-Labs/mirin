# sumi: Metal's own engine

Status: **decided, under way** (2026-11-13; steps 1 to 3 done by
2026-11-15). Metal stops being "GPUI plus patches" and grows its own engine,
**sumi** (墨, the ink that goes on washi). This doc is its direction and
roadmap. `gpui-next.md` keeps the history of how Metal got onto upstream
GPUI, and `forks/sumi/README.md` says what is in the tree and how to build,
test and pick into it.

## Decisions

| Question | Decision |
| --- | --- |
| Track upstream GPUI or own the code? | **Own it.** One last sync with Zed, then a hard fork. Fixes from upstream are picked by hand, not merged. |
| Upstream PRs to Zed | **None.** Nothing in the roadmap waits on Zed. |
| Platforms | **Linux (Wayland, Dashi first), macOS, Windows.** iOS, Android and the web are out. |
| Native components | **Later, macOS only**, on NativeGPUI's model (section 5), after the core is ours. On Dashi and Windows the drawn components are the native ones (styled by the app using the unstyled behaviors in `@mirinjs/metal-ui`). |
| Shape of the engine | **Minimal and retained.** It keeps only what Metal calls, and the frame is built around what changed (section 3). |

## Terminal rendering (2026-12-18)

Sumi handles text layout and atlas reuse. Its grid and caret helpers serve the
Rust host internally. The host still resolves each
terminal cell, colour, shape, underline and background from the current
document. The original [Latty study](latty.html#measure) separates them by replaying
the same 172 × 43 grid commands through the earlier and updated release
hosts. On an M3 Pro, median CPU frame construction went from 5.81 to 2.00 ms
for two alternating screens and from 5.76 to 3.12 ms for new text in every
row. These are host measurements. They include the changes in
`crates/mirin-metal` and exclude GPU presentation.

[Two repeat measurements](latty.html#measure) compare hosts at `fa56726f`
and `cefe1086`, both with the grid enabled. With new values on every row,
median CPU frame time fell from 2.850 to 1.225 ms in the first replay and
from 3.115 to 2.135 ms in the second. Alternating two previously seen
screens took 1.87 and 1.93 ms respectively in the first replay. In the
repeat both hosts took 2.135 ms. Each replay alternates host order across
four runs of 60 frames per workload. Each host receives identical commands.
Separate verification passes matched all 240 scenes, including glyphs,
on both macOS and Linux ARM64. The timings here come from the Mac.

- [Fixed-cell layout](../../forks/sumi/crates/sumi/src/text_system/line_layout/grid.rs)
  uses the normal frame retention ranges and font-generation check. A
  window remembers at most 128 additional shaped lines. Entries include
  the text, size and exact font runs. Text over 512 bytes, over 96 runs or
  containing tabs takes the regular path. Positions and paint styles are
  computed for each use. This cache helps a line that disappears for a
  frame, for example when scrolling back.
- [Glyph tiles](../../forks/sumi/crates/sumi/src/window/glyph_tiles.rs)
  remember at most 512 lookup results per draw, keyed by the full
  `RenderGlyphParams`. A hit reuses only the raster offset and atlas tile.
  Clearing at the start of every draw prevents carrying those handles
  across frames or device recreation.
- [Glyph outlines](../../forks/sumi/crates/sumi-wgpu/src/cosmic_text_system/outlines.rs)
  keep at most 256 outlines as the font's hinting left them, by face, glyph
  and device size. A glyph is drawn at up to four places in a pixel, and
  hinting it is most of what each takes and gives the same outline. Faces
  with bitmaps, and emoji, take the regular path. A test compares all
  printable ASCII at every place with the rasterizer's own.
- [Apple sized fonts](../../forks/sumi/crates/sumi-apple/src/text_system/sizes.rs)
  reuse up to 128 Core Text faces and metrics by face ID, size and the
  alternate size used between adjacent equal runs. Registering fonts
  clears them. The attributed string is filled once where safe, with
  boundaries counted in UTF-16. This removes repeated font creation
  even when every character in a line changes.
- A retained drawing records how the edges of its current clip round
  to device pixels. [Clip reuse](../../forks/sumi/crates/sumi/src/elements/retained/clip.rs)
  keeps one result for the same bounds and scale. When nested drawings
  share that clip each still records its own rounding constraints. Masks,
  transforms, colours and paint order remain attached to every primitive.
  A 172 × 43 replay of 896 screen rewrites used less host CPU in all six
  alternating pairs. The median dropped from 3.00 to 2.77 CPU seconds.
  This included window startup, patch application and draw work.
- The host's [Menlo grid path](../../crates/mirin-metal/src/text_grid/paint/menlo.rs)
  can reuse the positions of ASCII letters and digits in the four system
  faces. It checks glyphs, advances, fallback runs and byte offsets before
  substituting current IDs at paint. Only rows of 8–512 UTF-8 bytes with up
  to 96 font runs, printable ASCII and basic Han ideographs qualify.
  Punctuation, spaces, ideographs and font boundaries stay in the layout.
  Bundled Menlo, other families and contextual text use regular shaping.
  A Core Text test compares all printable ASCII pairs in four faces and
  two sizes, plus mixed Han runs. For wide cells on any platform, the
  [advance lookup](../../crates/mirin-metal/src/text_grid/paint/advances.rs)
  walks forward once, restarting if a reordered glyph asks for an earlier
  byte.

### Grid work per draw (2026-12-19)

A 120 Hz display gives the whole pipeline 8.33 ms between refreshes.
The host can save work at three different points.

- The [patch reader](../../crates/mirin-metal/src/patch/ops/grid.rs)
  reads one or more rows in the renderer's field order. It scans
  unsigned cell indices and unescaped strings directly. Serde reads
  header values, escaped strings, underline details and opacity. A
  different field order within a span retries just that row.
  A blank row occupies a line without allocating span storage. The
  entire patch must parse before it can change the document. This
  leaves the wire format and negotiation unchanged.
- The host sizes a grid canvas directly and keeps the wrapper when a
  grid needs opacity. Row canvases created together can share one pen
  at the same scale, cell dimensions and type size. Horizontal positions
  require the same immutable line layout, cell geometry and origin.
  Each row supplies its own baseline, glyph substitutions and colours.
- Sumi verifies the complete raster key on every tile hit. One draw
  holds at most 512 entries. Visible monochrome glyphs in a layer can
  share a [paint operation](../../forks/sumi/crates/sumi/src/scene/sheet.rs).
  Each entry stores bounds, atlas tile, colour and subpixel variant.
  The clip and order belong to the run. Sumi builds the platform sprite
  layout when it batches the run. If every glyph intersects the clip, the
  layer can clip the combined bounds once. An inner mask that cuts into
  the run still needs per-glyph bounds for retained drawing.
  A move rechecks each glyph against the new mask and keeps the operation
  in its original slot so that nested retained ranges stay valid. The
  offscreen budget includes the run's allocated capacity. Individual
  glyphs still appear in scene comparisons. Emoji and subpixel text keep
  their usual raster and placement paths.

The parser check is available with `cargo test --locked --lib --release
grid_parse_time -- --ignored --nocapture --test-threads=1` from the
Rust host crate.

### From a patch to a new scene

The [headless replay](../../crates/mirin-metal/src/patch/ops/grid_replay.rs)
measures three steps separately. Decode takes a prepared JSON patch. Apply
updates the document. Draw covers refresh, layout, painting and clearing
the completed frame. Run it on macOS or Linux from `crates/mirin-metal`.

```sh
cargo test --locked --lib --release grid_frame_time -- --ignored --nocapture --test-threads=1
```

The tests rewrite 43 rows of 172 cells at 2× scale. They use one grid per
row, one grid for the whole screen, or six grids with a moving cursor.
Each row has coloured hex digits, box drawing and double-width characters.
A unit test checks the numeric IDs and field order against both grid
decoders and compares the result with Serde. The replay uses the native text system
and a test atlas. It warms 64 frames, times the next 640 and checks that
the last scene contains at least the expected number of digits.

On an M3 Pro with macOS 27.0.1 and Rust 1.99.0, we ran all six
orders of three release builds, with the same replay backported to
both earlier builds. Each column gives the median of six runs in µs.
The final column uses each run's p95.

| Mirin build | Decode | Apply | Draw | Full frame | Frame p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Starting host `79a0fa17` | 259.4 | 42.0 | 852.0 | 1154.2 | 1273.2 |
| Shared grid operations `bf4d5851` | 119.8 | 42.5 | 522.5 | 686.2 | 732.2 |
| Compact glyph runs | 121.4 | 41.4 | 452.4 | 615.5 | 653.2 |

Median user plus system CPU time for the whole test process, including
setup and warmup, went from 865 to 525 to 480 ms (`/usr/bin/time -l`).
The last change saves most of its time in drawing.

The totals time each whole frame. Adding stage medians can give a
different number. This measurement excludes the PTY, React, transport,
GPU and display. For visible delivery Latty can replay grid updates at
fixed deadlines and match row markers to compositor timestamps.

### Several rows in one patch

The same Mac ran eight trials of each case below, with each case in
each position twice. We took the medians of the eight runs and used the
same fixture in the earlier build. CPU includes setup and warmup.

| Build and grid layout | Decode µs | Frame µs | Frame p95 µs | CPU ms |
| --- | ---: | ---: | ---: | ---: |
| `172bb2e7`, 43 grids | 114.8 | 598.2 | 623.9 | 460 |
| Updated reader, 43 grids | 115.7 | 599.7 | 622.5 | 460 |
| `172bb2e7`, one grid | 241.6 | 572.0 | 598.4 | 440 |
| Updated reader, one grid | 107.2 | 438.1 | 459.5 | 345 |

For the same single grid, the reader cut decode time by 56% and total
frame time by 23%. Separate rows still have a benefit when only one
changes. A set replaces the entire grid, so a typing workload can send
much less data by keeping independently changing rows separate.

### Redrawing a grid and moving the cursor

A block cursor can move, change its letter or insert and remove its
label as it crosses a space. Those operations often share a patch with
the changing rows. In `674e3b9f` one cursor update made the host decode
every grid again through the general parser.

The [patch reader](../../crates/mirin-metal/src/patch/ops.rs) now reads
each compact grid directly, and its neighbours by their
[bytes](../metal.md#5b-performance) or with Serde. It keeps the original operation order. Views nested more than 48 deep still use
the complete parser so that the enclosing patch counts towards the JSON
nesting limit. [Tests](../../crates/mirin-metal/src/patch/ops/mixed.rs)
compare mixed patches with the general parser and cover truncated input,
duplicate fields, invalid strings and edited delimiters.

The row reader checks column numbers as it accumulates a `u32`. A second
digit after zero or an overflow leaves the row to Serde. Inlining the
unescaped string reader keeps the field names constant in the span loop.

We ran the [replay](#from-a-patch-to-a-new-scene) eight times per case on
the same Mac. The moving cursor test updates six grids of up to eight rows
and one view over the last row. We backported the same fixture to the
earlier build. The single-grid test has no cursor. Each case ran twice
in each position. Frame time includes decode, apply and draw. CPU time
covers the whole process, including setup and warmup.

| Host | Patch | Decode µs | Frame µs | Frame p95 µs | CPU ms |
| --- | --- | ---: | ---: | ---: | ---: |
| `674e3b9f` | Six grids and cursor | 507.2 | 860.0 | 889.7 | 650 |
| Updated | Six grids and cursor | 84.6 | 436.5 | 446.8 | 350 |
| `674e3b9f` | One grid | 106.8 | 436.8 | 449.6 | 350 |
| Updated | One grid | 83.7 | 413.8 | 419.9 | 325 |

The moving-cursor workload used 46% less CPU. Drawing still took about
325 µs. In a separate decode-only replay of a Latty recording, the cursor
crossed spaces and double-width cells as all 43 rows changed. Median
decode time over eight runs fell from 526.9 to 112.2 µs. A cursor moving
on its own took 1.6 and 1.8 µs respectively.

### Quotes, links and dimmed output

One escaped string in a log entry or an underline late in a row used
to cost two passes over its earlier spans. The compact reader now lets
Serde read the string from its opening quote or a single style value.
The host also accepts the opacity at the end of the grid without
reading the lines again. The [renderer test](../../packages/metal/test/text-grid.test.ts)
checks the field order used for this path. The [host tests](../../crates/mirin-metal/src/patch/ops/grid/tests.rs)
compare decorated rows with Serde and reject malformed escapes,
truncation, invalid numbers and repeated properties.

The [headless replay](#from-a-patch-to-a-new-scene) includes two more
versions of the moving cursor case. For each we changed the four trailing
cells on all 43 rows. One ends with the literal text `"ok"`, the other
with `link` underlined at 60% opacity. The control ends with four spaces.
We ran the same fixtures on `540bb6fd` and the updated reader on the
same Mac. Each row reports the median of eight release runs. For each
case the new build ran first four times. CPU covers process startup,
64 warmup frames and 640 measured frames.

| End of row | Decode µs | Frame µs | Frame p95 µs | Process CPU ms |
| --- | ---: | ---: | ---: | ---: |
| Quoted text | 341.2 → 81.5 | 700.0 → 441.9 | 711.1 → 448.9 | 530 → 345 |
| Dim link | 344.6 → 80.5 | 705.4 → 442.9 | 713.3 → 450.0 | 540 → 350 |
| Spaces | 86.2 → 80.0 | 437.4 → 433.2 | 443.5 → 440.6 | 340 → 340 |

In a separate Latty recording we wrote an underlined, dimmed `"ok"`
to the last four cells and moved the cursor as the screen changed.
The median time to parse and drop a patch fell from 385.5 to 107.4 µs
for a full screen and from 9.4 to 3.0 µs for a single row. Moving just
the cursor took 1.8 µs on both. That test excludes drawing and display.

### Font fallback in the Linux renderer

A missing glyph can make Cosmic Text search the installed fonts again
for every new row. An otherwise identical line with a changed counter
does not hit the complete line cache. Sumi's
[word cache](../../forks/sumi/crates/sumi-wgpu/src/cosmic_text_system/words.rs)
keeps the glyphs and advances of short non-ASCII words and blanks. A hit
copies the result, shifting the glyphs' byte indices to the word's new
location. This also reuses the result of an unsuccessful font search.

The cache holds at most 128 words of up to 32 bytes each for one set of
font attributes. Adding fonts clears it. Lines over 512 bytes, ASCII-only
lines, mixed styles, control characters, bidirectional runs and punctuation
that can form a ligature across a break keep the full shaping path.
The [tests](../../forks/sumi/crates/sumi-wgpu/src/cosmic_text_system/words/tests.rs)
compare shaped glyphs, font IDs, advances and byte ranges with Cosmic Text
and check invalidation when new fonts become available.

We ran `grid_frame_time` on Linux ARM64 with Rust 1.99.1 and DejaVu
Sans Mono in a Debian 12 container on the M3 Pro. The table shows a
repeat of the same 172 × 43 replay after all builds had finished.
With Noto CJK installed, the updated host used **43% less CPU time**
for the test process. Scene construction took less time in each pair.

| Font coverage | Mirin build | Median ms | p95 ms | CPU ms | Peak RSS MiB |
| --- | --- | ---: | ---: | ---: | ---: |
| Noto CJK installed | `7a506b11` | 3.458 | 3.707 | 2,607 | 32.4 |
| Noto CJK installed | `3b180042` | 1.879 | 2.616 | 1,490 | 32.5 |
| No face for 界 | `7a506b11` | 425.532 | 499.218 | 306,600 | 54.3 |
| No face for 界 | `3b180042` | 1.761 | 1.918 | 1,304 | 58.8 |

The first two rows use medians of four runs per build, reversing the
order each pair. Frame times exclude warmup. CPU and RSS cover the
whole test process, including startup and warmup. We used the sum of
user and system time and the high water mark from Linux `wait4`.
An earlier run alongside other builds measured 4.516 and 2.435 ms
per frame respectively, with Noto CJK available.

The last two rows are a single pair with 380 faces listed by fontconfig
and no match for `fc-list ':charset=754c'`. They illustrate the cost of
repeating a failed search. Peak RSS was 4.5 MiB higher in this pair.
A machine with coverage should use the first
two rows for comparison. To reproduce, check the installed fonts with
`fc-match monospace` and `fc-list ':charset=754c'` before running both
binaries under the same font configuration.

On X11 and on Wayland under Dashi, the release host at `3b180042`
matched `7a506b11` on all 240 Latty scenes per platform. The compiled
app also ran on each. These checks used software rendering in the same
container and do not measure Linux display cadence.

### Frame construction with Bun 1.5 (2026-12-19)

We compared `350d7b01` with `10d9d709` on the same M3 Pro. Latty sent
one 172 × 43 recording to both release hosts in alternating order.
These are medians of four runs of 60 frames per workload. Each entry
gives median / p95 CPU frame construction time in ms.

| Grid change | Earlier host | Updated host |
| --- | ---: | ---: |
| Cursor | 0.340 / 0.405 | 0.340 / 0.410 |
| One row | 0.520 / 0.790 | 0.445 / 0.835 |
| Two alternating screens | 2.170 / 2.365 | 1.620 / 1.940 |
| New values on every row | 1.945 / 2.380 | 1.840 / 2.305 |

Each platform matched all 240 previous glyph-inclusive scenes, including
the wide character and coloured shapes in the fixture. The Linux ARM64
run used software rendering under a nested Wayland compositor. It checks
correctness. The times above come from macOS.

The reader runs separately. In the release parser test, a 70,728-byte
batch took 292 / 341 µs with the general decoder and 184 / 211 µs with
the typed path. From `crates/mirin-metal` run
`cargo test --locked --release --lib patch::ops -- --include-ignored --nocapture --test-threads=1`.
The test compares the decoded operations first, alternates order for
220 iterations and excludes the first 20.

See the [Latty replay procedure](../../../latty/docs/performance.md)
and [process measurements](../../../latty/docs/benchmarks/resources.md)
in the adjacent checkout for the complete application.

The [driver](../../packages/metal/src/lib/text-grid-node.ts) sizes
each output row once and fills it with validated span properties.
The common full redraw is a batch of existing `set` operations. The host
[decodes this batch](../../crates/mirin-metal/src/patch/ops.rs) directly
into typed text grid properties when every envelope matches. A different
operation, extra field or malformed value takes the original parser for
the whole line. The wire format and negotiation are unchanged.

The [grid](../../crates/mirin-metal/src/text_grid/row.rs) groups adjacent
printable ASCII cells of a span. A byte offset still maps to one column.
Whitespace, shapes, control characters and changes of style end the run.
Wide and combining clusters keep their own placement. Each visible
monochrome glyph in a layer goes straight into its paint operation.
[Sumi](../../forks/sumi/crates/sumi/src/scene.rs) still records its
extent under inner masks and gives it the layer's draw order. Hidden
glyphs take the general path so a retained drawing can reveal them after
a move. For retained drawings, Sumi checks the fractional bits of the
display scale directly. Only positive powers of two use exact scaling.
This removes a logarithm from each rounding check and avoids classifying
a neighbouring fractional scale as exact.

To compare a local build on macOS, from `packages/metal` run
`bun bench/gates.ts "$HOST" --reference="$REFERENCE" --visible`. It checks
layouts, glyph-inclusive scenes, retained output, focus, scrolling and
reopen behaviour at the desktop's scale. Keep the default Wayland run for
forced scales, layer-surface races and subpixel output.

## Latty at 120 Hz

[Compare both grids](latty-120.html) or [read the measurements](latty-120.md).
In eight pairs per size on an M3 Pro, Latty used the same compiled driver
and PTY engine with the Rust hosts at `79a0fa17` and `3640fe94`.
At 172 × 43 the updated host used 20.6% less CPU time, with a saving
in all eight pairs. At 93 × 23 its median was 3.2% lower, with a saving
in four. Whole-app CPU fell 0.6% on the wide grid and rose 2.1% on
the smaller one.

The updated host showed 9,441 and 9,554 of 9,600 writes per size at
the compositor. The median gap was close to 8.33 ms on both grids,
but median write-to-visible delay was 29.37 ms and 19.15 ms. The
[replay without React](latty-120.md#replay-without-the-driver-or-pty)
used an earlier pair of builds and different input. Fewer host
instructions there did not yield a consistent CPU saving.

## Presenting a changed window on macOS

A 2 ms CPU draw can still take several refreshes to show up. On macOS 14
and later Sumi uses an [AppKit window display link](https://developer.apple.com/documentation/appkit/nswindow/displaylink%28target%3Aselector%3A%29)
on the main run loop. The [renderer](../../forks/sumi/crates/sumi-apple/src/metal_renderer.rs)
asks the layer for a drawable when it has a scene to present. Earlier
builds accepted drawables reserved by `CAMetalDisplayLink`. A window with
no work now takes no drawable. Synchronous resize presentation still uses
the Core Animation transaction. Older systems retain the shared
`CVDisplayLink` path.

The [window link](../../forks/sumi/crates/sumi-macos/src/display_link/window.rs)
can present a dirty window on the next main-queue turn when waking from
idle. A native tick, occlusion or detachment cancels the pending turn.
An animation requests a display tick. Both paths use the same Sumi
callback and respect the power, thermal and inactive-window limits.
Sumi can ask for another tick while preparing an already dirty window.
Presentation consumes that request. Any remaining animation callbacks
request their own tick afterwards.

On screens above 60 Hz, an isolated redraw can run on the main
queue while the display link stays paused. A second wake during a
pending or running turn records demand. At the end of the turn, an
unsatisfied request starts the link. This includes an animation, a
redraw held by a power limit and the brief period of continued
presentation after rapid input. A redraw given up to shorten the queue
starts the link before it returns.

Consecutive draws no more than 1½ refresh intervals apart keep
their deadlines even when the link pauses between them.
The [window's presentation clock](../../forks/sumi/crates/sumi-macos/src/display_link/window/presentation.rs)
can start half a refresh early and charges the draw to its original
slot. If an invalidation arrives any earlier, Sumi starts the link
and waits for the next tick. On screens up to 60 Hz, the first draw
still starts the link and an empty tick pauses it.

After eight draws in a row at the display's rate, redraws stay at least
half a refresh apart, on a tick or on the main queue. A screen shows one
drawable per refresh, so a second one would wait in Metal's queue and
delay every later frame of the stream. A slower window empties that queue
by itself. There the rule only made echoes wait: typing at rest took
about 1 ms longer, so an echo can draw right after its key.

One late update can also move a stream onto the display's ticks, where
each new state waits for most of a refresh before it is drawn. After
eight redraws in a row that are more than half a refresh old, Sumi gives
up one tick and draws the next update when it arrives. It does this at
most once a second. If no update follows, the next tick draws the state
it was holding. Sumi measures the age from the newest update, so a source
faster than the screen never loses a tick. Clearing the delay can cost one
update that a newer one replaces.

A continuous fast stream keeps the link running for smoother timing.
For 250 ms after a key press, wheel event, click or drag, the window can
pause it between on-time redraws to
deliver [keys](latty-latency.md#typing-during-continuous-output) and
[pointer input](latty-latency.md#wheel-and-drag-during-output) sooner.
A pointer that moves with no button held does not count, so passing over a
busy window changes nothing. The window keeps only the time of the last
input. The next frame checks that time, so an idle window needs no timer.
Changing the frame source clears the timestamp.

The scheduler reaches AppKit through a pause switch, so its
[link tests](../../forks/sumi/crates/sumi-macos/src/display_link/window/link_tests.rs)
run without a window. A [simulated 120 Hz display](../../forks/sumi/crates/sumi-macos/src/display_link/window/simulation.rs)
checks the delay and the missed updates over a stream. It models one
drawable per refresh, late updates and held frames. It cannot replace a
measurement on a screen.
Neither covers the event handlers in `window.rs` that report an input.

The display sometimes keeps a frame for a second refresh. A stream at the
display's own rate then stays one refresh behind, because each new frame
waits for the one before it. Sumi samples every eighth fast submission with
a [Metal presentation handler](https://developer.apple.com/documentation/metal/mtldrawable/addpresentedhandler%28_%3A%29)
and reads how long that frame waited to be shown. Outside a stream it
samples at most twice a second, to learn the shortest wait.

Without a queue the wait varies by less than one refresh. Two samples in a
row at least ⅞ of a refresh above the shortest mean a frame is queued. Sumi
then gives up one update and draws the next one, or the same one after 1½
intervals if nothing newer arrives. It waits 250 ms before trying again. If
a later sample shows no gain, that delay doubles, up to 8 seconds. A
superseded update can therefore go unseen.

Only a sequence number and a wait cross threads, packed into one atomic. The
handler never retains a window, scene or drawable. A new display link starts
with nothing learned. Metal reports no time for a dropped drawable, so a
resize or a failed draw leaves no sample. The wait is a scheduling hint. For
user-visible timing we measure when the compositor first shows a given
update.

AppKit can put a window on screen before it reports any occlusion
flags. Sumi seeds visibility from `NSWindow.isVisible` until the first
occlusion notification. From then on the flags decide, so a completely
covered window still counts as hidden. Without this distinction, an
immediate minimize could leave both the initial and the final state
hidden in Sumi while the driver still thought the window was visible.
The [native test](../../packages/metal/test/window-controls-macos-native.test.tsx)
minimizes the moment the controls move and checks both visibility events.
The display link still uses AppKit's occlusion flags throughout.

The desktop test used the same production Bun driver in both builds.
The earlier build paired Mirin `fa56726f` with Latty `44b0d86`. The updated
build paired Mirin `cefe1086` with Latty `81fee2f`. We ran six rounds
of foreground windows on an M3 Pro with macOS 27.0.1. At 93 × 23, median
time from posting a synthetic key to the matching compositor update fell
from 46.5 to 11.1 ms. The running program received the key in about
1.9 ms in both builds. With 60 Hz full-screen output, the observer saw
718, then 720, of 720 markers. Total application CPU per second of
scheduled output fell from 472.5 to 325 ms. These results include both
projects’ changes. They exclude physical keyboard delay and panel scanout.

The sibling Latty checkout has the procedure in `docs/terminals.md`, the
interactive comparison in `docs/terminals.html` and the executable hashes,
raw trials and interval experiments in `docs/benchmarks/`. It includes
Alacritty, Ghostty, Rio and WezTerm on both 93 × 23 and 172 × 43 grids.

## Presenting a fading caret (2026-12-18)

An active input is outside retained drawings. Its [caret](../../crates/mirin-metal/src/caret/blink.rs)
schedules a timer for each phase change. During a fade the host supplies
the opacity curve and its clock origin to [Sumi's scene](../../forks/sumi/crates/sumi/src/scene/caret.rs).
The scene records one paint operation and the corresponding quad, resolves
a layer's index when it closes and follows the quad through the stable sort.
Each presentation applies the current opacity to the original ink. A
finished fade drops its continuous presentation request and restores the
cadence of any other animations. A new scene discards the old indices.

On the [dashboard](store.html#caret), rebuilding only on phase changes
reduced the median number of renders in three seconds from 124.5 to 9
and process CPU from 450 to 245 ms. The GPU still presents the full
scene. A key, focus change, selection, composition or Reduce Motion
change still draws the current input immediately.

## 1. Where we are

Metal draws with sumi, `forks/sumi`: the GPUI crates of the zed repository
as they were at `703b5ac3` (2026-11-14, the last commit merged from Zed),
since moved, renamed and cut to what Metal calls (step 3, 2026-11-15). With
it go `forks/taffy-next` (taffy 0.15) and two small forks for a small app's
GPU memory (`forks/wgpu`, wgpu-hal alone, and `forks/gpu-allocator`), which
still follow their upstreams. What mirin changed against Zed up to the fork
point is `forks/sumi/MIRIN.md`, a closed record; what changed since is in
git, and what is taken from Zed from here is a row in `forks/sumi/PICKS.md`.

Until step 1 (2026-11-14) it built on forks of the crates.io release gpui
0.2.2, which Dashi 0.9 ships. That was a dead end: one crate with every
platform inside, a renderer upstream dropped, no releases since. Upstream
is split the way an engine should be: a core with no platform code, one
crate per platform, shared renderers (`gpui_wgpu` for Linux, `gpui_apple`'s
Metal renderer for macOS). sumi started from it.

mirin-metal calls the engine as it is: `src/gpui_api.rs`, the shapes its
code was written against on the 0.2.2 fork, was folded away at step 3
(section 7 says where each item went).

## 2. What sumi is

**A retained, GPU-drawn UI engine for one client: mirin Metal's host.**
Not a general GPUI. Its users are the patch protocol and `@mirinjs/metal`,
not Rust app authors, so its API can change whenever the host changes.

Principles:

1. **Retained by default.** A frame redraws and relays out only what
   changed. Today retention is patches in upstream's immediate-mode frame
   (the mask map, the device grid, element state scopes, the persistent
   layout tree, about 5,000 lines in `window.rs`, `taffy.rs`, `scene.rs`
   and `bounds_tree.rs`). In sumi it is the frame.
2. **Only what Metal calls.** Metal uses elements, styles, text, lists,
   scroll handles, focus and windows. It uses none of actions and keymaps,
   the inspector, `http_client`, hot reload, the profiler UI, screen
   capture or `gpui_tokio`. What it doesn't call goes, measured (binary
   size, RSS, first frame) before and after. Step 3 did the first round
   (section 7); the weight turned out to be in what the Linux platform
   linked for an editor (a keyring, portals, a regex engine, a second
   accessibility stack, image codecs), not in the core.
3. **Budgets, not hopes.** Every change that touches the frame runs the
   stress bench and the counter footprint against the last release host.
   The budgets in section 6 are the bar. A change that breaks one doesn't
   land.
4. **Dashi is the first platform, not the only one.** Dashi's own Wayland
   protocol (the unified title bar and glass, `dashi-chrome-v1`) sits in one `dashi`
   module of `sumi-linux` behind a `dashi` feature, so a plain Linux, macOS
   or Windows app builds without it. Layer surfaces (wlr-layer-shell),
   session lock (ext-session-lock-v1) and file drags (wl_data_device) are
   not Dashi's: any compositor with those protocols serves them, and they
   are unconditional. A layer or lock surface whose background is opaque
   is opaque (`sumi-linux`, `wayland/window.rs`, `draws_decorations`):
   upstream takes any surface the compositor does not decorate for a
   client-decorated window, whose shadows and corners need alpha, so such
   a surface was always presented with alpha and never named an opaque
   region, whatever its background. Only a toplevel draws decorations.
   The host opens a surface so when its app says `opaque`, which is what
   lets its text be subpixel (`docs/metal.md`, section 4); every other
   surface is transparent as before.
5. **Platform crates stay boring.** We barely change macOS and Windows.
   They stay close to upstream so picking its fixes stays cheap.

### Crates

As they are in `forks/sumi/crates` since step 3 (a package is named with
`-`, its library with `_`):

| Crate | From | What changes |
| --- | --- | --- |
| `sumi` | `gpui` | Retention becomes the frame (step 4). The persistent layout tree is the only layout tree. The inspector, hot reload, screen capture and `http_client` are gone; actions and keymaps stay until step 4 (section 7). |
| `sumi-macros` | `gpui_macros` | The derive and attribute macros, without the bench and inspector ones. |
| `sumi-util`, `sumi-shared-string` | `gpui_util`, `gpui_shared_string` | Unchanged. |
| `sumi-wgpu` | `gpui_wgpu` | Vulkan on Linux. Our memory and startup work (2 MiB blocks, pipelines on first use, no indirect validation) is in it. Without a GPU, `cpu/` paints the same scene on the processor (`docs/metal.md`, Linux). No web arm. |
| `sumi-apple` | `gpui_apple` | The Metal renderer and CoreText, for macOS. |
| `sumi-linux` | `gpui_linux` | Wayland first, X11 behind its feature. `dashi` module and feature. No keyring, notifications, file-chooser or OpenURI portal, and no accessibility adapter of its own (Metal publishes its tree). |
| `sumi-macos`, `sumi-windows` | `gpui_macos`, `gpui_windows` | Close to upstream. |
| `sumi-platform` | `gpui_platform` | Picks one of the three. |
| `collections`, `refineable` (with `derive_refineable`), `sum_tree`, `scheduler` | the same | Keep their names and stay crates of their own. This table once had them fold into `sumi`; they are small and general, and folding or renaming them would be churn without a gain. |

Out, and removed at step 3: `gpui_ios`, `gpui_web`, `http_client`,
`bench_metrics`, `ztracing` and `ztracing_macro` (the `mirin::startup` log
and `log` serve instead). `gpui_tokio` was never imported.

`forks/taffy-next` and the three AccessKit forks stay forks of their
libraries: they are small and have releases.

Every sumi crate keeps Zed's Apache-2.0 license and notice; our code in
them is under the same terms.

### Taking from upstream after the fork

About monthly, someone reads Zed's log for the crates sumi came from and
picks what fixes a bug we can hit or a platform change (a new macOS, a
Windows API, a Wayland protocol). Most of the value is in the platform
crates, which is why they stay close. Each pick is a row in
`forks/sumi/PICKS.md`: upstream commit, what it fixes, where it landed.

## 3. Restructuring the frame

What sumi's frame does, in order:

1. **Apply patches** from the protocol to the element tree. Each touched
   node marks itself and its ancestors dirty, with what kind of change
   (paint, layout, children).
2. **Lay out** dirty subtrees on the persistent taffy tree. Clean
   subtrees keep their nodes and answers; a moved subtree moves.
3. **Paint** dirty subtrees into their own scene ranges. Clean subtrees
   keep their primitives; a moved subtree's are offset, a hidden one's
   parked.
4. **Hit-test and access** from the same retained tree: the bounds tree,
   the mask map and the `access/` tree update for dirty subtrees only.
5. **Submit** the scene. The renderer uploads only changed ranges.

Upstream's element `request_layout` / `prepaint` / `paint` stays as the
way a node draws itself; what changes is that the window owns a retained
tree and calls it for dirty nodes, instead of rebuilding the tree each
frame and asking caches whether to skip.

What it should fix: select in a scroll view (the one bench still behind),
the last tenths of a millisecond on a keystroke, and the two trees
accessibility keeps today.

### Unified title bars on macOS

Mirin owns dragging in unified windows so AppKit and the custom toolbar
cannot both handle a double-click. The innermost eligible drag region
calls sumi's title-bar action. AppKit handles zoom and minimize. On
macOS 27, Fill only enlarges the window. Sumi remembers its previous
frame and restores it on a second Fill while the window remains zoomed
on the same visible screen. Standard title bars remain under AppKit control.

### Shared page textures on macOS

For a remote Core Animation tree the host places a clipped AppKit view
between the window material and the Metal view. The scene records a
surface without a pixel buffer. A destination-out blend clears color and
alpha at its paint order, respecting the content mask, rounded corners
and opacity. Later Metal commands draw the shell over the opening.
WindowServer composites updates from the producer independently of
the shell's refresh rate. This path uses a private macOS layer class
and needs a compatible local runtime.

The scene holds each IOSurface-backed pixel buffer and its producer lease
together. The Metal renderer uses the Core Video texture cache to sample
packed BGRA or RGBA pages and keeps the existing two-plane video path.
Each command buffer that samples a page holds its own reference to the
lease until completion. Dropping a scene during a tab switch or a resize
therefore cannot let the producer write into a texture still in use.
The host handles import failure through the [embed protocol](../metal.md#embedded-surfaces-macos).

### Moving what was drawn (2026-12-27)

Scrolling a wall of 2,500 cards ran 13 M instructions a frame, most of them
to copy last frame's drawing a few pixels on. What a frame repeats is now
shared or put off:

- **A scene is a list of pieces.** What a frame draws anew goes into its
  sheet ([sheet.rs](../../forks/sumi/crates/sumi/src/scene/sheet.rs)), which
  no later frame changes. A retained subtree copied is its
  [pieces](../../forks/sumi/crates/sumi/src/scene/pieces.rs) copied: which
  stretch of which sheet, how far it moved, what its draw orders are raised
  by, which masks it is under. Its primitives are touched once, to write what
  the renderer reads. A sheet little is left of is let go of, and that little
  copied. Draw orders inside a subtree are given by how far each primitive or
  copy may show wherever the subtree goes, not by what shows of it now.
- **A row that left a virtual list is set aside**
  ([aside.rs](../../forks/sumi/crates/sumi/src/elements/retained/aside.rs)),
  under the terms and the budget of one a plain scroll view leaves out, at
  most 512 in a window. It goes when anything it read is notified, or when
  its version or what it is laid out under changed. The host's layout map
  keeps its nodes as long (`PRUNE_EVERY`); a row whose nodes were dropped is
  drawn anew, which records them. One a frame only measured loses its drawing
  (`RetainedState::unplaced`): that was in the lists of the frame before.
- **A drawing under a resting pointer moves**
  ([pointed.rs](../../forks/sumi/crates/sumi/src/elements/retained/pointed.rs))
  while the pointer is over the hitboxes in it that were hovered when it was
  painted. When it comes to others the subtree is drawn anew, as every frame
  of a scroll did before with the row and the card under the pointer. Never
  during a drag or a capture, after keys or a touch, or for text with
  clickable ranges, which reads where the pointer is.
- **Records inside a moved drawing hear of the move when they are next looked
  at** (`plan::Carried`), as of where their ranges are. Whole moves at exact
  scaling add up; before any other, what is owed is told.
- A dispatch node that takes nothing is a few words to copy, and where most of
  what changed primitives are clipped to has changed, the renderer takes all
  of it as damaged.

User-space instructions a step, whole process tree, in millions (a wall of
2,500 cards, React rows memoised):

| | before | after |
|---|---|---|
| Scroll the wall | 12.8 | 4.9 |
| Scroll a long list | 3.1 | 2.1 |
| Resize the window | 23.8 | 10.8 |

What is left of the wall's: rows drawn anew because the pointer came to
another card (a fifth), rows seen for the first time, and writing the
renderer's lists. Two thirds of a resize is layout.

Mirin-metal's `retain::gpui_tests` compare each of these with drawing
everything, stacking included, and sumi's `scene::pieces` tests compare what
a copy writes with what its primitives, copied one by one, do.

## 4. Order of work

| Step | What | Effort |
| --- | --- | --- |
| 1 | **Switch to upstream.** Done 2026-11-14: select in a scroll view, the footprint at 1.5 and layouts at other scales closed; `forks/gpui`, `forks/taffy`, `forks/blade-graphics` and the second build deleted. | done |
| 2 | **Last sync** to Zed `main`. Done 2026-11-14, at `703b5ac3`: upstream's reworked renderer (a depth buffer and an opaque pass, batching by kind, paths as tiles, Levien's shadows) with every mirin row on it; section 6 has what it cost and what it didn't. | done |
| 3 | **Become sumi.** Done 2026-11-15: the crates moved to `forks/sumi/` and renamed, the out-of-scope crates dropped, what Metal never reaches removed and measured (the release host is 32.9 MB where it was 46.1), Dashi's protocol behind `dashi`, `src/gpui_api.rs` folded away. Section 7 has the table and what was left in. | done |
| 4 | **The retained frame** (section 3). | 1–2 weeks |
| 5 | **Native slots** (section 5): the engine's `NativeSlot`, the protocol's `native` node, drawn fallbacks everywhere. | about a week |
| 6 | **AppKit host.** | 1–2 weeks, needs a Mac |

Steps 1 to 4 are verifiable here on Linux. Dashi 0.9 ships the 0.2.2
build; the switch reaches Dashi in the release after it.

## 5. Native components (macOS, later)

[NativeGPUI](https://github.com/Cafekery/NativeGPUI) (MIT, macOS 26)
shows the model: **the engine owns layout; the OS owns the pixels.**

- **Engine:** a `NativeSlot` element takes a place in layout like any
  other and reports its bounds, clip and visibility each frame.
  `PlatformWindow::native_host()` is optional; only `sumi-macos` has one.
- **macOS:** a host keeps an `NSView` per slot above or below the GPU
  view and carries values and events across. We port NativeGPUI's
  approach, not depend on it: it targets GPUI's API and macOS 26 only,
  and its seven `gpui_macos` patches are ones `sumi-macos` takes as its
  own.
- **React:** a `native` node kind in the patch protocol. Components such
  as `<NativeButton>` in `@mirinjs/metal` fall back to a drawn
  component wherever there is no host, so the same app gets
  AppKit controls on macOS and Dashi's on Dashi. The API needs the
  owner's sign-off (`docs/api-design.md`) before step 5.
- **Limits:** a native view above the GPU view isn't clipped by drawn
  content, so scroll clipping and popovers need the host's care; a
  retained subtree that moves moves its native views; a native view
  brings its own accessibility.

## 6. Budgets

Measured with `runbench.sh` (stress bench, frame medians of two runs at
scale 1) and `footprint.tsx` (counter app). Each budget is the better of
the two hosts built for Dashi 0.9 (`host-09`, the default build, and
`host-next-09`, the upstream one), so moving to upstream may not cost what
the fork already won:

| Measure | host-09 | host-next-09 | Budget |
| --- | --- | --- | --- |
| select, type, hover (ms) | 2.05, 1.05, 2.1 | 2.05, 1.55, 2.25 | 2.05, 1.05, 2.1 |
| grow, scroll, resize (ms) | 3.2, 2.3, 2.45 | 1.75, 2.8, 2.2 | 1.75, 2.3, 2.2 |
| select in a scroll view (ms) | 2.55 (host-r5) | 3.35 | 2.55 |
| grow in a scroll view (ms) | 3.55 (`host-main`) | 2.95 (`host-next-main`) | 2.95 |
| scroll across (ms) | 2.4 (`host-main`) | 2.9 (`host-next-main`) | 2.4 |
| stress app RSS at idle | 202 MB | 195 MB | 195 MB |
| counter: RSS, GPU memory, first frame | 59 MB, 14 MB, 33 ms | 68 MB, 32 MB, 40 ms (round 5) | 59 MB, 14 MB, 33 ms |

Grow in a scroll view and scroll across were measured at the start of step
1 on the hosts built at its base (`host-main`, the default build, and
`host-next-main`, the upstream one; medians of two runs, 2026-11-14) and
joined the table then. Step 1 is done when the upstream host meets every
budget within noise (0.2 ms, 3 MB). Later steps lower them; when a step
does, the table moves with it.

**Step 1, frame time (`sumi-frame`).** The upstream host with the frame
lane's changes (`gpui-next.md`, "State, what is left, and the default"),
beside the two hosts at the base, the same day on a quiet machine, medians
of two interleaved runs:

| Frame (ms) | `sumi-frame` | `host-next-main` | `host-main` |
| --- | --- | --- | --- |
| select, type, hover | 1.6, 1.0, 1.75 | 1.9, 1.4, 2.15 | 1.85, 1.0, 1.95 |
| grow, scroll, resize | 1.45, 2.65, 1.8 | 1.95, 3.05, 2.0 | 3.3, 2.55, 2.3 |
| select in a scroll view | 1.65 | 3.1 | 2.2 |
| grow in a scroll view, scroll across | 1.7, 2.35 | 2.95, 2.9 | 3.55, 2.4 |
| stress RSS at idle, at the end | 194, 282 MB | 193, 280 MB | 203, 312 MB |

It meets every frame budget but scroll, which is at the default build's
that day (2.65 against 2.55, within noise) and 0.35 ms over the 2.3 the
table took from an earlier session.

Step 1's footprint lane (`sumi-footprint`, `gpui-next.md`, "sumi step 1: a
small app's footprint, and other scale factors") measured the footprint
rows again on the hosts at step 1's base, and the one the table lacked, the
stress app at 1.5:

| Measure | default build (`host-main`) | upstream at the base (`host-next-main`) | upstream after the lane | Budget |
| --- | --- | --- | --- | --- |
| counter RSS | 59.7 MB | 67.3 MB | 64.9 MB | 59 MB |
| counter GPU memory | 13.8 MB | 31.8 MB | 16.2 MB | 14 MB |
| counter first frame | 30–34 ms | 35–40 ms | 30–33 ms | 33 ms |
| stress app RSS at idle, at 1 | 197 MB | 188–192 MB | 185–187 MB | 195 MB |
| stress app RSS at idle, at 1.5 | 211–213 MB | 228–233 MB | 196–202 MB | 215 MB |

The counter's RSS is the one still over by more than noise: the binary's
size and 1.7 MB of heap.

**After the switch (2026-11-14).** The one host Metal now builds
(`host-sumi1`, both lanes merged) beside the 0.2.2 build at step 1's base
(`host-main`), interleaved on a quiet machine, medians of two runs:

| Measure | sumi | 0.2.2 build | Budget |
| --- | --- | --- | --- |
| select, type, hover (ms) | 1.65, 1.1, 1.85 | 1.8, 0.95, 1.9 | 2.05, 1.05, 2.1 |
| grow, scroll, resize (ms) | 1.5, 2.45, 1.8 | 3.2, 2.4, 2.3 | 1.75, 2.3, 2.2 |
| select, grow in a scroll view (ms) | 1.8, 1.65 | 2.05, 3.5 | 2.55, 2.95 |
| scroll across (ms) | 2.2 | 2.2 | 2.4 |
| stress RSS at idle, at the end | 193, 280 MB | 203, 312 MB | 195 MB |
| at 1.5: grow, scroll, RSS at idle | 1.6 ms, 2.8 ms, 204 MB | 6.6 ms, 2.7 ms, 216 MB | 215 MB |
| counter: RSS, GPU memory, first frame | 65.6 MB, 16.2 MB, 30–34 ms | 59.6 MB, 13.8 MB, 34–35 ms | 59 MB, 14 MB, 33 ms |

Every budget is met within noise (0.2 ms, 3 MB) but the counter's RSS,
6 MB over: the larger binary (24 MB of code against 18) and 2 MB of heap.
It is the first thing step 3 measures, since removing what Metal never
calls is what shrinks the binary. From here the budgets are this table's
sumi column, with the counter's RSS held at 59 MB as the target.

Layouts and drawings: identical to the upstream build before the switch
(`grid`, `browser`, `scroll`, `scroll-fractional`, with `--scene`);
retained against `MIRIN_METAL_RETAIN=0` identical at 1 and 1.5 (those and
`across`); against the 0.2.2 build, the known `browser` card and hover
lines only. `MIRIN_METAL_ACCESS_CHECK=1` over the stress bench: no
complaints. Not checked: Dashi's layer surfaces, session lock and file
drag on a real session with this engine (`gpui-next.md`, step 4's half
day by hand); Dashi takes this engine only after that.

**After the last sync (2026-11-14).** The host at Zed `703b5ac3`
(`forks/sumi/MIRIN.md` has what changed shape) beside `host-sumi1`,
interleaved, medians of two runs; the machine was shared that evening, so
the last column is the frame's instructions on the window's thread
(`--features profiling`, `stress.tsx --low`), which load does not move,
against the host before the sync:

| Measure | after the sync | `host-sumi1` | instructions, after / before (M) |
| --- | --- | --- | --- |
| select, type, hover (ms) | 1.7, 1.0, 1.95 | 1.65, 1.05, 1.9 | 7.04 / 7.16, 3.91 / 3.97, 7.10 / 7.22 |
| grow, scroll, resize (ms) | 1.6, 2.95, 2.15 | 1.5, 2.6, 1.95 | 7.36 / 7.62, 13.03 / 12.87, 8.25 / 8.89 |
| select, grow in a scroll view (ms) | 1.85, 1.65 | 1.8, 1.7 | 8.21 / 8.23, 8.21 / 8.73 |
| scroll across (ms) | 2.4 | 2.3 | 8.95 / 9.07 |
| stress RSS at idle, at the end | 194–195, 279–280 MB | 192, 279–281 MB | |
| at 1.5: grow, scroll, RSS at idle | 1.7 ms, 3.1 ms, 205 MB | 1.5 ms, 2.6 ms, 205 MB | |
| counter: RSS, GPU memory, first frame | 65.3 MB, 16.2 MB, 28–33 ms | 65.1 MB, 16.2 MB, 27–28 ms | |

Two rows were over by more than noise that evening, and were settled the
next day on a quiet machine against main with the sync's checker
(`host-main2`):

- **Scroll and scroll across.** By the clock, scroll read 0.3 ms dearer
  and scroll across 0.25 to 0.5 in some sessions and level in others (a
  48-frame median moves by 0.3 ms from one session to the next). Over
  200-frame scrolls, three interleaved runs each, they are level: scroll
  3.1 ms against 3.1, scroll across 2.4 against 2.5, with fewer
  instructions (14.06 M against 14.48, 9.04 M against 9.36) and the cycles
  within what the runs differ by (scroll across 8.25 M against 7.92).
  A profile of 600 frames of scroll across has the same samples inside the
  frame on both (3,190 against 3,207). The frame the bench times ends
  where painting does, so the renderer's new passes are not in it, and a
  host that never uses a depth buffer scrolls no faster. Nothing was found
  to fix but the bounds a primitive shows in, which the copy asked for
  through a call (inlined).
- **The counter's GPU memory** was 4 MB up (20.3 MB): upstream's depth
  buffer, 1.9 MB at 800 by 600, did not fit what was left of the first
  2 MiB block and took a 4 MiB one. A window now gets its depth buffer with
  the first frame that has 128 quads (`forks/sumi/MIRIN.md`): the counter
  is at 16.2 MB again, as before the sync, and builds one pipeline fewer
  before its first frame. The other ways were dearer or did less: an
  allocation of its own for the depth buffer still adds its 1.9 MB
  (18.1 MB); a first block it fits in is 4 MiB for every app; 16 bits of
  depth still do not fit the first block beside the atlas and are too few
  for a frame of more than 65,535 quads, each of which has a depth of its
  own.

What the sync did cost, and what was done about it, is in
`forks/sumi/MIRIN.md`: upstream's split of every rounded quad into five
primitives made every frame of the stress bench 3.5 M instructions dearer
until small quads were drawn whole again, and a copied line's glyphs took a
deferred way into their lists until only nested layers did.

Layouts: identical to `host-sumi1` (`grid`, `browser`, `scroll`,
`scroll-fractional`). Drawings differ from it by upstream's design, so the
check is the host against itself with `MIRIN_METAL_RETAIN=0` and `--scene`:
identical at 1, 1.25 and 1.5 (those four and `across`): 19 checks of 19
with `bench/gates.ts`, whose hosts are driven by `settle` and hear no real
pointer (the evening of the sync three of them could not be got clean with
the script before it, because one host of a pair heard a hover the other
did not).
`MIRIN_METAL_ACCESS_CHECK=1` over the stress bench: no complaints.
Screenshots of the example browser (a card, a scroll area, a popover, a
menu, a dialog, a hover card, typography) and of the stress app with
shadows, in the window and scrolled, differ from `host-sumi1`'s only in
what the pointer hovers; the counter and a small dashboard, drawn without
a depth buffer, are the pixels they were with one. macOS and Windows were
not built here.

**After becoming sumi (2026-11-15).** The host at the end of step 3
(`host-a11y` in section 7's table) beside the host before it (`host-sync2`),
interleaved, medians of three runs of the stress bench and of two rounds of
three counter starts. The machine was busier than on the days above, for
both hosts alike:

| Measure | sumi after step 3 | before (`host-sync2`) |
| --- | --- | --- |
| select, type, hover (ms) | 2.1, 1.4, 2.2 | 2.1, 1.5, 2.2 |
| grow, scroll, resize (ms) | 2.0, 3.1, 2.2 | 2.0, 3.1, 2.0 |
| select, grow in a scroll view (ms) | 2.5, 2.2 | 2.4, 2.3 |
| scroll across (ms) | 3.2 | 3.1 |
| stress RSS at idle, at the end | 188–192, 277–278 MB | 191–192, 279–280 MB |
| counter: RSS, GPU memory, first frame | 63.3 MB, 16.2 MB, 31–35 ms | 65.5 MB, 16.2 MB, 33–38 ms |

Nothing is slower beyond noise (0.2 ms, 3 MB); step 3 changed no code a
frame runs. The counter's RSS is 2.2 MB down and still 4 MB over the 59 MB
target, which stays. Section 7 says where the rest is.

## 7. Step 3: what was removed, and what it bought

Step 3 (2026-11-15) made the engine sumi: the crates moved to
`forks/sumi/crates` under their own names, the crates out of scope were
dropped, what Metal never reaches was removed with a measurement after each
removal that changed the binary, Dashi's protocol went behind a feature and
the shim over the engine was folded away.

**Where the weight was.** Candidates came from the release host's symbol
table (code size by crate, `nm --size-sort`) against what
`crates/mirin-metal` calls on the platform (the clipboard, focus, window
controls, displays and key dispatch; no dialog, URL, credential,
notification or appearance call). The core was never the weight: all of
`sumi` is 1.0 MB of code, and actions, keymaps and key dispatch together
24 KB. The weight was in what the Linux platform linked for an editor and
never started for a Metal app: `zvariant` and `zbus` 5.2 MB (most of it
generated for the keyring and the portals), `regex` 0.6 MB for one
character class, a second AccessKit stack, and image codecs.

Each row is a commit. Sizes are the release host's (`lto = "thin"`, not
stripped); the counter's RSS is the median of two rounds of three starts
(`footprint.tsx`), the stress app's idle RSS one run (`stress.tsx
--only=idle`). GPU memory was 16.2 MB and the first frame 29 to 38 ms on
every row, the spread of one host's own starts.

| After | File (bytes) | Code, `.text` (bytes) | Counter RSS | Stress idle RSS |
| --- | --- | --- | --- | --- |
| Before (`host-sync2`, main at step 2) | 46,074,528 | 25,475,138 | 65.5 MB | 192 MB |
| The move and rename | 46,068,984 | 25,475,298 | | |
| iOS, the web, `http_client`, `bench_metrics`, `ztracing` dropped | 45,962,912 | 25,427,650 | 65.5 MB | 192 MB |
| Image formats: PNG, JPEG, GIF, WebP, BMP, ICO (and SVG); no DDS, EXR, farbfeld, HDR, PNM, QOI, TGA, TIFF | 44,233,224 | 24,447,858 | 65.3 MB | 192 MB |
| No keyring (`oo7`) and no system notifications (`notify-rust`) on Linux | 38,213,720 | 20,631,682 | 63.9 MB | 191 MB |
| Of the portals, only settings: no file chooser, OpenURI or inhibit | 37,543,152 | 20,264,434 | 63.4 MB | 190 MB |
| The emoji-presentation check is a table, not a `regex` | 35,322,248 | 19,463,138 | 63.0 MB | 190 MB |
| The inspector, hot reload and screen capture (behind features nothing enabled; the inspector also in debug builds), then the `dashi` feature and the shim | 35,316,928 | 19,451,570 | 62.8 MB | 191 MB |
| No AccessKit adapter of the engine's own on Linux | 32,898,176 | 17,950,594 | 63.3 MB | 190 MB |
| The same without the `dashi` feature | 32,815,280 | 17,945,698 | 62.9 MB | |

The host is 13.2 MB smaller (29%) and has 7.5 MB less code. The counter's
RSS followed by 2.2 MB, not by 13: of the binary, 21.0 MB was resident
before and 18.2 to 18.7 MB is now, of a file of 33 MB. Most of that is code
no Metal app runs, mapped because the kernel maps a file in the page cache
around each fault in large pieces, so the resident share shrinks more
slowly than the file. The last three rows differ by less than one host's
runs do (0.3 MB). What is left to take, largest first: `naga` (1.3 MB, the
shader compiler, needed while shaders are compiled at start), `zbus` and
`zvariant` (1.6 MB, now for Metal's accessibility tree, the settings portal
and the sleep and power listeners), `wgpu-core` and `wgpu-hal` (1.1 MB),
SVG text (`rustybuzz`, `fontdb`, 0.5 MB) and X11 (0.3 MB). The 59 MB target
needs another way than removal: how the binary is laid out and mapped (code
that runs kept together, the rest never touched), which is a build
question, not an engine one.

**Stripped.** The sizes above are of unstripped builds, and so is "13.2 MB
smaller": both ends of that table are sumi. A package ships the host
stripped, and beside the engine before sumi (blade) the stripped host is not
smaller at all. Release builds on one machine, `strip` 2.46:

| Host | Unstripped (bytes) | Stripped (bytes) | Code, `.text` | `.rodata` |
| --- | --- | --- | --- | --- |
| Before sumi (`host-main`, the 0.2.2 build at step 1's base) | 33,556,464 | 25,511,592 | 19,069,794 | 1,715,144 |
| sumi before step 3 (`host-sync2`) | 46,074,528 | 34,990,728 | 25,475,138 | 2,721,656 |
| sumi, `main` at `a3778f2` (2026-11-15) | 33,682,480 | 25,594,248 | 18,421,010 | 2,160,288 |

So step 3 took 9.4 MB off the stripped host, and what ships is 0.08 MB
(0.3%) larger than the host before sumi: 0.65 MB less code, 0.45 MB more
read-only data, 0.26 MB more unwind tables and relocations. Dashi's
package measured 26.5 MB against 25.5 MB with its own build flags; the
order is the same. The 8 MB between unstripped and stripped is the symbol
table; there is no debug info in either.

**An idle host against the engine before sumi (2026-11-15).** Dashi saw
about 4 MB more RSS a host at rest (six shell hosts, 156.7 MB to 179.3 MB).
Measured here on radv: each host in turn in one nested compositor, a layer
surface with a line of text (a shell host) and a deferred host that never
opens (a host kept warm), `/proc/<pid>/smaps` six seconds after the start,
three rounds interleaved under the bench lock, medians, MB:

| | Before sumi | `main` | Difference |
| --- | --- | --- | --- |
| With a surface: RSS | 61.4 | 65.4 | +4.0 |
| – anonymous (heap and `mmap`) | 8.3 | 10.1 | +1.8 |
| – the host's own file, code | 14.1 | 15.5 | +1.4 |
| – the host's own file, read-only data | 3.0 | 3.9 | +0.9 |
| – every other library (LLVM 24.7, the driver, glibc, …) | 36.0 | 35.9 | −0.1 |
| Kept warm, no window: RSS | 53.7 | 58.9 | +5.3 |
| – anonymous | 7.0 | 9.3 | +2.3 |

Two things, then. **The file** is 2.3 MB of it: more of the host's own code
and read-only data is resident (naga and wgpu-core against blade's thinner
layer), though the file is the same size. Those pages are the page cache's:
every host of one binary shares them, so six hosts pay them once, and the
kernel takes them back under pressure. Their count also moves by a
megabyte from one start to the next with nothing changed. **Anonymous
memory** is the part each host really pays, 1.8 to 2.3 MB more, and it is
all in one place: a 2.7 MB malloc arena of the background thread that
prepares the GPU context (`wgpu_prepare.rs`), where the device and the
parsed shaders are allocated, against a main heap 1.1 MB smaller.

Is it the prepared GPU context? In part. With the preparation switched off
(a build with an environment switch, for this measurement only) a host with
a surface holds 1.6 MB less (65.2 to 63.7 MB; anonymous 10.1 to 8.9): the
same objects are then allocated on the main thread, in the heap everything
else reuses. A host kept warm without it is 18 MB, since it has loaded no
driver, which is the 40 MB a warm host exists to have ready. The
preparation stays: it is 20 ms of a start.

Where software Vulkan is all there is (a cloud VM, lavapipe), it is skipped
(2026-12-30): `prepare` keeps hardware adapters only and readied nothing,
but loading the drivers had mapped lavapipe's LLVM, which never unloads.
A host kept warm went from 6.8 to 2.8 MB private and 48 to 24 MB RSS (four
hosts, two rounds, no GPU). It counts as software when the chosen driver
files or `VK_LOADER_DRIVERS_SELECT` name only lavapipe, or when there is
no render node and no NVIDIA device; a cloud image should set
`VK_DRIVER_FILES` to lavapipe's manifest, as its virtio GPU has a render
node but no 3D.

What was cheap, and is done: **the subpixel shaders are parsed ahead only
for a host that asked for subpixel text** (`MIRIN_METAL_TEXT=subpixel`).
Every host parsed both shader sets as it started and kept both modules for
as long as it lived, and a host that draws text in grays, which is the
default, never used the second. Without it a host holds 1.05 MB less
anonymous memory, with a surface (10.10 to 9.05 MB) and kept warm (9.30 to
8.25), in every one of three interleaved rounds, and spends 4 ms less of a
background thread at each start; a subpixel host parses them ahead as
before, and a subpixel pipeline in a host that did not ask parses them when
it is first made. With one binary and the switch alone, RSS went from 64.8
to 63.6 MB with a surface and from 58.8 to 57.9 kept warm.

What is left, 0.7 to 1.3 MB of anonymous memory a host over the engine
before sumi, is the device and the first shader module in that thread's
arena. `GLIBC_TUNABLES=glibc.malloc.arena_max=1` in a host's environment
puts them in the main heap and gives back another 0.5 to 0.6 MB (8.55 MB
with a surface, 7.62 kept warm, against 8.3 and 7.0 before sumi). It is
not set by the host: one arena means every thread's allocations take one
lock, and nobody has measured a frame with it. A launcher that wants the
memory can set it for its hosts, and should measure first.

**What a removal means for an app.**

- An image in a dropped format fails to decode, as an unknown file does.
- On Linux the engine's `write_credentials`, `read_credentials` and
  `delete_credentials` answer with an error, `prompt_for_paths` and
  `prompt_for_new_path` with an error, `prevent_idle_sleep` with an error,
  and a notification is the trait's no-op. A URI or a path is opened with
  the system's opener (xdg-open and its kin, upstream's first choice)
  without the OpenURI portal behind it. Metal called none of them; dialogs
  and notifications come to Metal through mirin's own feature modules
  (`docs/metal.md`, M4). The `Platform` trait keeps the methods, so macOS
  and Windows are as they were.
- An image is loaded from a path, an embedded asset or bytes, never a URL.
- The engine publishes no accessibility tree on Linux; Metal's own
  (`src/access/`) is the one a screen reader gets, as before.

**Left in, and why.**

- **Actions and keymaps.** 7 KB of code, and woven into what Metal uses:
  the dispatch tree that carries key events and focus is built from key
  contexts and action listeners, and `Window::dispatch_keystroke` goes
  through the keymap. Taking them out is rewriting dispatch, which is step
  4's.
- **The sleep and power-mode listeners.** The engine uses them: a window
  draws less often in low-power mode and refreshes after a wake.
- **The settings portal** (`ashpd`, with that feature alone): a Wayland
  window's cursor theme and size, the button layout and the appearance come
  from it.
- **The profiler** (`sumi/src/profiler*`, 8,000 lines behind the `profiler`
  feature, which nothing enables): it is in no binary, and the platform
  dispatchers of all three platforms report to its always-built part. Not
  touched without a macOS and a Windows build at hand.
- **The randomized element tree and the seed harness**: test-only, in no
  binary.
- **`InspectorElementId`**, as an empty type: `Element`'s three methods keep
  the parameter so an element picked from Zed needs no change.
- **The WebGL instance-data path of `sumi-wgpu`**: dead now that there is no
  web target (its switch is `cfg!(target_family = "wasm")`), a few KB, left
  for the renderer's next change.
- **iOS conditions in `sumi-apple`**: the crate is not built here.
- **SVG text, X11, the GL fallback**: an app can meet each.

**The `dashi` feature.** `sumi-linux`'s `dashi` module
(`src/linux/wayland/dashi.rs`, with the protocol's bindings in
`dashi/chrome.rs`) holds what is Dashi's own: the unified title bar
(`dashi-chrome-v1`), its global, its object and its events, and since its
version 2 each surface's glass (`GlassPanes`, sent by `wayland/glass.rs`
with the frame; `docs/metal.md` "Glass (Dashi)"). `sumi-platform`
passes the feature on and `crates/mirin-metal` enables it by default.
Without it the module is types that are never made, so the Wayland
client and window need no condition; nothing is bound, a window that asks
for a transparent title bar keeps the compositor's (xdg-decoration) and
`chrome_controls` answers `None`: what any compositor but Dashi gives
today. Checked in the nested Dashi compositor: the default host hears
`controls` (76 by 38), the host without the feature keeps the standard
title bar. Both builds pass clippy, the tests and the gates, and CI's
`metal` job builds and tests both on Linux.

**Where the shim went.** `src/gpui_api.rs` is gone:

| Was | Now |
| --- | --- |
| `focus`, `draw`, `update`, `keep_running_without_windows`, `on_window_closed`, `on_wheel` and `ScrollWheelEvent`, `paint_line`, `box_shadow`, `stretchable`, `prewarm_fonts`, `observe_visibility` | The engine's own calls at the call sites: `window.focus`, `window.draw(cx).clear(cx)`, `cx.update`, `cx.set_quit_mode(QuitMode::Explicit)`, `cx.on_window_closed`, `.on_scroll` and `ScrollEvent`, `ShapedLine::paint`, a `BoxShadow`, `Retained::stretchable`, `TextSystem::prewarm_fonts`, `window.observe_window_visibility` |
| `scroll_max`, `list_scroll_max` | `ScrollHandle::max_offset` and `ListState::max_offset_for_scrollbar`, points read by axis |
| `LayerShellOptions`, `LayerAnchor`, `LayerMargin`, `Layer`, `KeyboardInteractivity`, `with_surface` | `surface.rs`, which parses them: `LayerSurface`, `LayerAnchor`, `LayerMargin`, the engine's `Layer` and `KeyboardInteractivity` (stand-ins off Linux, where the engine has no layer shell), `with_role` |
| `application` | `drive.rs`, its only caller |
| `parse_keystroke` | `sim.rs`, its only caller |
| `set_scroll_snap` | Removed: sumi always paints scroll views at whole device pixels, and `MIRIN_METAL_SCROLL_SNAP` is no longer read |

**Checked.** Gates 19 of 19 against `host-sync2` after the rename alone and
after every commit that touched the engine, and for the host without
`dashi`. `crates/mirin-metal`: `cargo fmt --check`, clippy and the tests
(239 and 9) with and without `dashi`. `MIRIN_METAL_ACCESS_CHECK=1` over the
stress bench: no complaints. Timing and footprint: section 6.

**Not checked.** macOS and Windows were not built: the machine has the
distribution's toolchain with the Linux target alone (no rustup, no Apple
or Windows `std`), so `cargo check --target` cannot start. What was done
instead: the dependency graph resolves for `aarch64-apple-darwin` and
`x86_64-pc-windows-msvc` from the lockfile; every file of `sumi-macos`,
`sumi-windows` and `sumi-apple` parses (`cargo fmt --all`); no old crate
name, removed item or removed feature is left in them (searched); and their
changes are the rename, import order, the `bench-support` atom out of their
conditions, and the screen capture module and methods. CI's `metal` job
builds macOS; nothing builds Windows, so `sumi-windows` is the crate most
likely to hold a mistake. The unit tests inside sumi's crates were not run
at this step; section 8 has what it took to run them.

## 8. The checks nobody had run

Dashi moved onto sumi with four checks open. What each turned out to be:

**sumi's own unit tests.** They did not build from `forks/sumi`, for four
reasons, none of them Zed's workspace as such:

- its manifest did not patch taffy to mirin's fork, which
  `crates/mirin-metal` does for it, and the layout code calls what only the
  fork has (`contains`, `below_changed_since`, `set_layout_epoch`);
- three files the tests read were not brought over: IBM Plex Sans Regular,
  Lilex Regular and Bold (`assets/fonts/`) and a JPEG with an EXIF
  orientation (`crates/sumi/examples/image/`). They are Zed's, at the fork
  commit, with their licenses beside them;
- one of mirin's own tests had never been compiled
  (`a_glyph_of_a_line_moved_by_whole_device_pixels_keeps_its_variant`, in
  `window.rs`: it named `place_glyph_x` without importing it), and one of
  upstream's read a field mirin's text system no longer has;
- the platform crates' tests need `sumi`'s `test-support`, which only a
  build of the whole workspace turns on.

With those, all but four of the 623 passed or were upstream's to skip. The
four each said something:

| Test | What it found | What was done |
| --- | --- | --- |
| `sumi-util`: `logging_preserves_diagnostics_and_callers` | A logged error's target was `sumi-linux::…`, the directory's name, where the module is `sumi_linux`: `RUST_LOG=sumi_linux=debug` did not show it. The rename's doing. | Fixed (`log_error_with_caller`): the target is the module path. |
| `sumi`: `border_widths_to_taffy_use_stroke_snapping` | Upstream rounds a border to a device pixel before layout; sumi lays out lengths as authored, on purpose (`AbsoluteLength::to_taffy`: Dashi's apps at 1.25 and 1.5). | The test now says what sumi does (`border_widths_go_to_taffy_as_authored`). |
| `sumi`: `test_fractional_padding_does_not_make_a_fitting_container_scrollable` | The same decision, seen from outside: 4.25 px of padding around a 42 px child in a 50 px box overflows by half a pixel and scrolls by it, as in a browser. Upstream rounds the padding to 4 and it fits. | Kept and ignored, with the reason. It is a real difference from upstream: an app that pads by a fraction gets a scroll range of a fraction. |
| `sumi-wgpu`: `remove_deallocates_tile_space_for_reuse` | It put a 700 px tile beside another in the first color texture, which is 512 across here (`FIRST_COLOR_ATLAS_SIZE`, for a small app's memory). | The tile is 400 px. |

They run in CI's `metal` job on Linux: `cargo test --locked --workspace
--lib --tests` in `forks/sumi`, which has a lockfile of its own for it, and
`cargo fmt --all --check`. Not run: the 99 doc tests (five minutes; they
pass by hand), and the macOS and Windows crates' tests, which build only
there.

**Font fallback by weight, the static case.** A family in separate files, a
weight each (Thin and Regular, cut from Noto Sans's static files and named
as those are: `tests/fonts/MirinTestWeights-*.ttf`), gives the file of the
weight asked by name and as a fallback, whichever file the system read
first, and a weight between the files gets one of them as CSS picks (300 is
Thin, 700 is Regular); nothing was wrong. `tests/text_weight.rs`,
`a_family_of_static_files_gives_the_file_of_the_weight_asked` and
`a_fallback_of_static_files_is_the_file_of_the_weight_of_the_text`. One
thing the test met on the way: a family is usable by name only if its
faces have an "m" (`load_primary`), which is upstream's rule.

**Sweep gradients in Noto's emoji.** None. Of the 4,012 colour glyphs of
Fedora's `Noto-COLRv1.ttf` (google-noto-color-emoji-fonts 20260921), walked
with fontTools through every layer, transform, composite and nested glyph,
not one reaches a `PaintSweepGradient` or `PaintVarSweepGradient`: 1,735
use a linear gradient and 1,805 a radial one. The module's comment said "a
handful" and now says none. A sweep gradient in another font is drawn as
one flat colour, the mean of its stops.

**An inactive window under a check.** A window under a check counts as
active whatever the compositor says, so a check could not see how an
inactive one draws (a focus ring is not shown in one). A check can now say
so itself: the `deactivate` and `activate` window simulations
(`{"sim":{"kind":"window","action":"deactivate"}}`, `docs/metal.md` section
2), which call `Window::simulate_active_status` here: the activation
observers hear it and the window is drawn again, and under a check it
holds until the check says otherwise. A host that takes them says
`"activation":true` in its `protocol` line.
`drive::tests::a_check_makes_its_window_inactive_and_active_again`.
