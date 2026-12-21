# @mirinjs/metal (alpha)

Write native desktop windows in React with hooks, state and flexbox styles.
Mirin Metal uses sumi, Mirin’s fork of [GPUI](https://www.gpui.rs), to draw
the UI on the GPU.

Install the renderer with `bun add @mirinjs/metal@next react@19`. The host is
a separate executable: pass its path to `spawnNativeHost`.

From the repository root, build the host and run the counter.

```sh
bun install
cargo build --manifest-path crates/mirin-metal/Cargo.toml --locked --bin mirin-metal-host
bun packages/metal/demo/counter.tsx
```

The counter uses a single view as the root of the window.

```tsx
import { useState } from "react";
import { render, spawnNativeHost, Text, View } from "@mirinjs/metal";

function Counter() {
  const [count, setCount] = useState(0);
  return (
    <View style={{ flex: 1, alignItems: "center", justifyContent: "center", gap: 12 }}>
      <Text style={{ fontSize: 28 }}>count: {count}</Text>
      <View style={{ padding: 12, borderRadius: 8, backgroundColor: "#3b82f6" }}
            onPress={() => setCount((c) => c + 1)}>
        <Text style={{ color: "#ffffff" }}>tap me</Text>
      </View>
    </View>
  );
}

const host = "crates/mirin-metal/target/debug/mirin-metal-host";
render(<Counter />, spawnNativeHost(host));
```

Wrap siblings in one `<View>`. When a fragment has multiple roots the
renderer draws only the first and warns when the root count changes.

## How it works

Bun runs the React component tree. A custom renderer built on
`react-reconciler` sends the first tree to `mirin-metal-host` over stdin.
The host advertises its capabilities at startup. When it supports patches,
later commits send only the changes. The wire format is newline-delimited
JSON.

The Rust host lays out the tree and draws the window with sumi. It sends
events back over stdout. The renderer uses each event’s node ID to call
the matching handler, such as `onPress`.

## Shared application state

Import the store explicitly when several components read the same state.
Create it once for the owner. An ordinary component can keep using React state.

```tsx
import { useState } from "react";
import { Text, View } from "@mirinjs/metal";
import { createStore, useStore } from "@mirinjs/metal/store";

function Inbox() {
  const [inbox] = useState(() => createStore({ unread: 3 }));
  const unread = useStore(inbox, (state) => state.unread);
  return (
    <View onPress={() => inbox.setState({ unread: 0 })}>
      <Text>{unread} unread</Text>
    </View>
  );
}
```

Use `useSelected(store, "activeId", id)` for a single selected string or
number in a list. Only the old and new ID buckets receive the selection
change. `setState` shallowly merges immutable updates. Use a synchronous
`store.batch(() => { … })` to publish several writes together. See
`docs/api-design.md` and the interactive guide in `docs/metal/store.html`.

## Starting an app

`bun app.tsx` runs React's development build (Bun leaves `NODE_ENV` unset),
JavaScriptCore's eight collector threads and Bun's once-a-second collection
timer. An app people keep open starts through the package's bin, which sets
`NODE_ENV=production`, `BUN_JSC_numberOfGCMarkers=1` and
`BUN_GC_TIMER_DISABLE=1` and then becomes `bun app.tsx`, or a bundle of it
kept in the user's cache while the app's files are as they were when it was
built (`--dev` and `MIRIN_METAL_BUNDLE=0` always run the sources):

```sh
bunx mirin-metal run app.tsx
```

A launcher that spawns apps itself passes `driverEnv()` as their environment.
See `docs/metal.md`, section 6.

## Desktop applications

Run `bun packages/metal/demo/editor.tsx` from the repository root
after building the host. The two-window text editor demonstrates
`createApplication`, cancellable quit, native file dialogs, the clipboard,
selectable read-only text, undo, single-instance launches and application
menus. Choose **Window → Remember** to save the outer frame.
The demo restores it on an available display when the window reopens.
Run `bun packages/metal/demo/background.tsx` to try a tray menu,
notification activation and a scoped idle guard. The
[file transfer example](demo/file-transfers.tsx) demonstrates native drops.
The [desktop guide](../../docs/metal/desktop.md)
covers platform requirements, `mirin-metal build`, `mirin-metal pack-update`
and signed updates.

## API

The alpha includes `View`, `Text`, `TextInput`, `ScrollView`, `Image`, `Svg`,
`Dots` and `Embed`. Use `@mirinjs/metal-ui` for controls, menus, forms and
other unstyled parts. See `docs/api-design.md` for the public API and
`docs/metal.md` for platform support and protocol details.
