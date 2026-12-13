# Native diagnostics

## Inspect a window

Pass a separate timeline to each development window you want to inspect.
The constructor keeps 128 interactions by default and accepts 1–4096.

```tsx
import { NativeEventTimeline, render, spawnNativeHost } from "@mirinjs/metal";

const timeline = new NativeEventTimeline(100);
const host = spawnNativeHost(binary, { timeline });
const root = render(<Editor />, host);

// Inspect an interaction with <TextInput testID="draft" ... />.
const recent = timeline.inspect(root, "draft");
const last = recent.at(-1);
console.log(last?.bounds, last?.frame?.latencyMs);
```

Use `entries()` for the full chronological snapshot, `entries(nodeId)` for
one native node, and `clear()` to forget the history. `inspect` looks up a
mounted test ID. The timeline records the renderer's numeric node ID or
`root`, event kind, sequence, receipt time, painted geometry when available
and frame timing. It keeps no test IDs, key values, text, file paths, raw
events or logs.

This enables `MIRIN_METAL_TRACE=1` for that host. Timing uses the first
observed render trace at or after the event reached Bun. Several inputs can
share a frame. An input with no subsequent observed render has a null frame.
The two pipes are independent, so scheduling delays and changes to the
system clock can affect this measurement. It estimates time to drawing,
without measuring display presentation or proving that the event caused
the frame. An explicit `onStderr` callback still receives the original
lines and should treat them as private.

## Local crash metadata

Call `attachCrashReporter(host, { appId, appVersion })` only after the
person opts in. The resulting promise resolves to a local report path on an
unexpected host exit or null after a clean or requested exit. The record
includes the app identifier and version, host package version, timestamp,
platform, architecture and exit code or signal. A host that exits before
announcing its version or runs an older protocol leaves `hostVersion` null.

The reporter writes inside `appPaths(appId).data/crash-reports`, keeps ten
reports by default and accepts `maxReports` from 1 to 100. It sends nothing
over the network and never includes the timeline, stderr or document data.
The reporter and timeline are independent opt-ins.

## Editor draft recovery

In the example editor, opt in with
`MIRIN_EDITOR_RECOVER=1 bun demo/editor.tsx` from `packages/mirin-metal`.
After an unexpected native window exit, Bun opens a replacement window
with its last unsaved text and saved baseline. A recovered window won't
restart again if its replacement host fails. Clean documents, normal exits
and explicit discards need no recovery. A Bun process failure or an edit
that never reached Bun cannot be recovered. This option creates no recovery
files and does not enable crash reporting.

The editor keeps up to 100 snapshots and 2,097,152 UTF-16 units in each
direction of its in-memory history. Revert asks for confirmation and checks
the draft revision before and after reloading. Save compares the current
file with the saved text and checks file identity and metadata again before
replacement. If a second window saved first, use Revert to reload or Save
as to keep a different copy. These checks detect conflicting writes but
cannot lock out a separate application between the final check and rename.
