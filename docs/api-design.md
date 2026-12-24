# Mirin Metal API design

The alpha exposes the packages below. The owner signs off on public API
changes. The [architecture](architecture.md) describes the running system.
The [Metal specification](metal.md) covers the full protocol, feature flags
and platform support.

| Import | Public surface |
| --- | --- |
| `@mirinjs/metal` | React renderer, primitives, host transport, window hooks and simulation types |
| `@mirinjs/metal/store` | Opt-in app state with `createStore`, `Store<S>`, `useStore` and `useSelected` |
| `@mirinjs/metal-ui` | Unstyled parts, `LayerHost`, `ThemeProvider`, `useTheme` |
| `@mirinjs/metal-ui/behaviors` | Hooks for plain views, including undo and selection |
| `@mirinjs/metal-ui/kernel` | `definePrimitive`, `createParts`, `createHook` |
| `@mirinjs/metal-ui/tailwind` | `TailwindStyles`, `tw` |
| `@mirinjs/metal-ui/icons` | Lucide icons |
| `@mirinjs/metal-ui/icons/create` | `createLucideIcon` and icon types |

## Application state

The [store guide](metal/store.html#api) describes the opt-in subpath. The
renderer and the rest of the package keep their existing imports. There
is no default store, provider, scheduler or state message on the wire.
Create an instance once per owner, such as a window or terminal session.

```tsx
import { useState } from "react";
import { Text, View } from "@mirinjs/metal";
import { createStore, type Store, useSelected, useStore } from "@mirinjs/metal/store";

type Queue = { current: number | null; count: number };

function Row({ queue, id }: { queue: Store<Queue>; id: number }) {
  const current = useSelected(queue, "current", id);
  return (
    <View accessibilityState={{ selected: current }}
      onPress={() => queue.setState({ current: id })}>
      <Text>{current ? "Selected" : "Open"}</Text>
    </View>
  );
}

function Panel() {
  const [queue] = useState(() => createStore<Queue>({ current: null, count: 2 }));
  const count = useStore(queue, (s) => s.count);
  return <View><Text>{count} jobs</Text><Row queue={queue} id={1} /><Row queue={queue} id={2} /></View>;
}
```

- `getState()` returns the current stable, read-only snapshot. Treat it as
  immutable, including nested objects. `setState(partialOrUpdater)` merges
  own enumerable fields one level deep. An updater reads the latest snapshot.
  Equal fields under `Object.is` preserve the snapshot and skip publication.
- `useStore(store, select, equal?)` uses React’s `useSyncExternalStore`. A
  pure selector can retain the previous result with a comparator. The
  default is `Object.is`. An ordinary subscription can run the selector
  even when the component skips a render.
- `useSelected(store, field, id)` reads a boolean. Its subscription is
  indexed by the field and an application string or number ID. Only
  listeners for IDs leaving or entering the selection need to run.
  IDs use Map equality, so both signed zeros match and NaN matches NaN.
- `subscribe(listener)` and `subscribeKey(field, id, listener)` return an
  idempotent unsubscribe. Listeners take no arguments and read `getState()`.
  Each notification pass snapshots subscriptions. Removal takes effect
  immediately. New subscriptions wait for another pass. A listener can
  write again. Failures are collected in an `AggregateError` after delivery.
- `batch(() => { … })` groups synchronous writes. The callback must return
  `undefined`. A throw or invalid return restores that batch’s starting
  snapshot. A nested failure can be caught by its caller. Only the
  outermost successful batch publishes, and only when the result differs.
  Side effects and later asynchronous work cannot be rolled back. Await
  outside the batch and check that the owner is still current.

[Latty](metal/latty.html) uses per-tab stores with separate subscriptions
for the cursor, rows and grid geometry. The [queue workload](metal/store.html#evidence)
compares the cost of keyed selection against simpler local state.

## 1. Driver and rendering

```tsx
import { render, spawnNativeHost, Text, View } from "@mirinjs/metal";

const host = spawnNativeHost("../../crates/mirin-metal/target/debug/mirin-metal-host", {
  title: "Notes",
  width: 680,
  height: 480,
});
const root = render(
  <View style={{ flex: 1, padding: 24 }}>
    <Text>My notes</Text>
  </View>,
  host,
);
```

Run this from `packages/metal` after building the host.
`spawnNativeHost` returns a `NativeHostTransport`. Call it once outside
the component tree. `render` accepts one root element and a `NativeTransport`.
The returned `NativeRoot` provides `unmount()`, `lastTree()` and
`nodeId(testID)`. The transport owns the window and process. Call
`host.close()` to end it.

- `View`, `Text`, `TextInput`, `ScrollView`, `Image`, `Svg`, `Dots` and
  `TextGrid` represent native elements. Place strings in `Text`. Use `createPortal`
  for an overlay that must escape a clipped parent. They are element types
  for JSX, not functions to call.
- `useHostProtocol()` reports capabilities announced by the host. Use the
  window hooks to observe scale, activation, appearance, chrome and glass.
  [Driver exports](../packages/metal/src/index.ts) and
  [types](../packages/metal/src/types.ts) list the available events,
  styles and handles.
- The `mirin-metal run [--dev] <entry> [args...]` launcher selects the
  React environment. Apps supply the host path.

## 1a. Windows and surfaces

The running API uses [NativeHostOptions](../packages/metal/src/host-options.ts)
and the transport. `setTitle`, `setSize` and `setMinSize` request updates.
Supply both dimensions of a size together. With `deferred: true`, `open`
creates a window and `hide` keeps the host ready to reopen it. Use
`onExit` for process exit details.

For a Wayland panel, pass `surface` to `spawnNativeHost` or `open`.

```ts
const panel = spawnNativeHost(binary, {
  title: "Panel",
  surface: {
    layer: "top",
    anchor: ["top", "left", "right"],
    exclusiveZone: 36,
    keyboard: "on-demand",
  },
});
```

- Layer surfaces also accept `margin`, `namespace`, `opaque` and `output`.
  An opaque surface promises to cover every pixel. Unpainted areas appear
  black. Use `setExclusiveZone` to update the space reserved for a panel.
- A lock surface uses `role: "lock"` and accepts only `opaque` and `output`
  alongside the role. An explicit `unlock()` releases the lock. Ending the
  process leaves the session locked.
- Each surface can target a named output. The host waits up to three
  seconds for a missing named output, then exits. Start one host per
  screen to cover multiple outputs.
- `capabilities: ["shell.toplevels"]` enables the Linux taskbar API
  (`onToplevel` and `toplevel`).
- `titleBar` defaults to `"standard"`. Dashi and macOS support `"unified"`,
  placing the toolbar beneath native controls. Other platforms fall back to
  the standard title bar. `useWindowChrome()` reports the effective style,
  occupied bounds and whether the controls can move. Set `dragRegion` on
  a view to let the user move the window. Double-clicking zooms the window
  or follows the title-bar preference on macOS. Interactive children keep
  their own presses.
- `useHideWindowControls(hidden)` requests hidden controls while any
  mounted component asks for them. `useWindowControlsOrigin({ x, y } | null)`
  requests a position in window pixels when the compositor supports it.

The accepted window configuration design (2026-10-29) also describes a
manifest with per-window view modules, app identity and capability grants.
That layer is future work. See [runtime design, section 10](metal/spec.html#config).

## Desktop services and distribution

The owner approved the [desktop API](metal/desktop.md) and selectable
read-only fields on 2026-12-12. The alpha includes `createApplication`, named windows,
cancellable quit, per-host `desktop` services, launch forwarding, app paths,
login items, native application menus, local crash reports, update
staging, driver updates on Linux and Windows, application updates on macOS
and Linux, `mirin-metal build` and `mirin-metal pack-update`.
The menu API replaces a host's command list in one request. A listener
receives a command ID only for the current accepted menu. The optional
`UpdateCandidate.installAndRestart` requires explicit quit consent.
On 2026-12-21 the owner asked for updates to carry whole macOS apps:
`pack-update --kind tree`, `stage(onProgress)` and `removePreviousVersion`.
On 2026-12-22 the owner approved going back from a release that crashes
before it proves itself: `rollBackFailedUpdate` and `UpdateCandidate.hasFailed`.
The same day the owner asked for updates through GitHub Releases, with normal
versions, as a framework feature: `githubReleases`, `pack-update --kind pack`,
and versions wherever a release number was accepted. `createUpdater` and
`useUpdater` are the flow on top, so an app only draws the button.
`mirin-metal build --version`, `keygen` and `release --github` are the
publisher's half, and `packagedVersion` is the version a build was given.
`mirin-metal build --aot` (2026-12-23) is opt-in, while Bun calls it experimental.
The [editor demo](../packages/metal/demo/editor.tsx) exercises the
window and file APIs. Existing applications can keep using a single
`spawnNativeHost` transport. Its return type extends `NativeHostTransport`
with a required `desktop` object. Existing custom transports can omit it.

The [desktop services](metal/desktop.md) extend each host independently.
Prompt cancellation returns false from `confirm` and null from file and
window pickers. Notifications and tray actions report intent back to the
driver, which owns the choice to reopen or quit. Rich clipboard methods
accept explicit text fallbacks and PNG bytes. Window sharing requires a
system picker and an explicit `stop()`. The [timeline](metal/diagnostics.md)
is opt-in and records event metadata without input contents.

Window placement belongs to `host.desktop`. `windowBounds()` and
`setWindowBounds()` use the same `DesktopWindowBounds` shape so an app
can save and restore a frame. The position is relative to one display,
including when displays have different scales. `setAlwaysOnTop()` requests
a stacking level. The app decides which positions to remember. Subscribe
with `onDisplayChange`, `onSystemSleep` and `onSystemWake`. See the
[placement contract](metal/desktop.md#window-placement) for fallback
behavior and platform limits.

Use `<TextInput readOnly value={text} />` to keep selection, focus and copy
while refusing user edits. The application can still change the value.
`accessibilityState.readonly` alone describes a field to assistive technology
and does not control editing. See the [field protocol](metal.md#read-only-fields)
for compatibility with older hosts.

## 1a2. Embedded surfaces

`Embed` and `EmbedProps` are implemented in the alpha. The public API
proposal from 2026-12-08 awaits owner sign-off.

```tsx
<Embed socket="/run/user/1000/page.sock" style={{ flex: 1, borderRadius: 10 }} />
```

The socket is the producer's absolute path. The Linux host displays frames
from that process and routes input directly to it. The element accepts
image-like layout styles and has no input handlers. Check `protocol.embed`
for support. See the embedded surfaces section of [Metal](metal.md).

## 1b. Metal UI

The owner approved the unstyled parts model on 2026-12-03. The design draws
on UI SDK (vercel-labs/ui, Apache-2.0). A primitive supplies options,
state, an API and named parts. Parts map state to handlers, focus,
accessibility and data attributes. Apps supply the look.

- A part accepts a value or state function for `style` and `className`.
  The behavior's style applies first, then classes, then the explicit
  style. `children` can be a node or a function of state. Use `render`
  to replace the view while keeping the behavior.
- App handlers run first and can call `preventDefault()` on preventable
  events. Behavior-owned props include `focusable`, `focusGroup`,
  `focusTrap`, `occlude` and `onWindowKeyDown`.
- Change callbacks follow `on<Value>Change(value, { reason, event? })`.
  Passing the value makes the part controlled.
- State attributes include `data-state`, `data-disabled`, `data-highlighted`,
  `data-selected`, `data-pressed`, `data-focused`, `data-invalid`,
  `data-side`, `data-align`, `data-orientation` and `data-slot`.
- The theme and Tailwind translator share `color`, `radius`, `space`,
  `font`, `control` and `mode` tokens. Mount `TailwindStyles` to enable
  `className` and `LayerHost` for overlays. Missing class resolution
  triggers a development warning.

See the [Metal UI guide](metal/metal-ui.md) for composition examples and
the [parts exports](../packages/metal-ui/src/parts/index.ts) for the
complete set of controls.
