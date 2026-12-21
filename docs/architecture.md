# Mirin Metal architecture

This document describes the running alpha. [Metal](metal.md) specifies the
element tree, commands, events and platform behavior. The
[runtime design](metal/spec.html) and [desktop shell plan](metal/shell.html)
also describe work that has yet to ship. The [store guide](metal/store.html)
and [Latty case study](metal/latty.html) follow application updates through
the running stack.

## Processes and ownership

```text
Bun application                                  mirin-metal-host
React components and state                       Rust main thread
        |                                                |
React reconciler  ---- trees, patches, commands ---->  sumi window
        |                     stdin                      |
Current handlers  <---- protocol and input events --- layout, paint, input
                             stdout
```

The app calls `spawnNativeHost(binary, options)` once outside React. The
[transport](../packages/mirin-metal/src/host.ts) starts a child with
`Bun.spawn`, forwards startup options in the environment and reserves its
stdin and stdout for newline-delimited JSON. Stderr carries diagnostics.
A host owns at most one visible window or surface at a time.

The [host entry point](../crates/mirin-metal/src/bin/host.rs) parses startup
options and announces its protocol. A reader thread parses driver lines
and sends typed messages over channels. A writer thread serializes native
events. The [window driver](../crates/mirin-metal/src/drive.rs) bridges
incoming messages into the async event loop. The main thread owns sumi,
the window and GPU state. Input and updates wake the loop as needed.

The Rust examples use the library's `run` entry point with channels directly.
They queue a `DriverMessage::Tree` before calling `run`. For a regular
window, `run` waits up to two seconds for that message before displaying
the fallback tree passed as its second argument.

The [engine](metal/engine.md) lives in its own Cargo workspace in
`forks/sumi`. The host builds it by path and carries the patches needed by
its dependency graph in [its manifest](../crates/mirin-metal/Cargo.toml).

### Snapshot ownership and updates

An application can own a `@mirinjs/metal/store` instance per window or
session. A shared instance is an explicit choice. The hooks subscribe
through React, so an update still follows the normal reconcile, commit
and host negotiation path. The Rust host remains the authority for
selection inside a text field, scrolling, input dispatch and painting.
Application selection uses application IDs, independently of host node IDs.

The renderer skips move planning on a commit that only changes node
heads. The host checks a cached child position against the expected ID
before use. An index miss scans siblings and refreshes that position.
A successful patch of up to eight sets can reuse validated paths to
refresh copies of changed virtual rows, including containing rows of
nested lists. Structural operations and changes to list membership keep
full synchronization. When the view's retention rules are unchanged, the
same paths invalidate each affected retained ancestor once. A change to
hover, layout or other retention rules falls back to walking the tree.
A rollback discards the index and the paths.

Latty keeps VT history in its own Rust engine. Its driver applies typed
frame messages to a tab store and preserves unchanged row references.
Only a host that advertises `textGrid` receives native grid nodes. The app
can still draw rows using views. Neither path adds a Mirin protocol version.

## A React commit

1. [render](../packages/mirin-metal/src/render.ts) mounts a React root on
   a transport. The reconciler records host instances and their current
   props. Handlers stay in Bun.
2. The driver waits briefly for the host's initial `protocol` event.
   The transport replays it to late subscribers. A silent, older host gets
   full trees. With patch support the initial tree carries stable IDs.
3. [Tree synchronization](../packages/mirin-metal/src/lib/tree-sync.ts)
   emits changes to nodes and their ordering after each commit. A rejected
   patch triggers a `resync` request. The host discards further patches
   until a complete tree restores the document.
4. The host lays out the current document, draws it through sumi and
   maintains hit testing, text editing, focus and accessibility state.
5. A native event names the target node. The driver validates the event,
   looks up the live instance and invokes its current handler. Discrete
   updates flush before the next discrete event. Text hashes and revisions
   keep late input and selections associated with the right value.

## Window lifecycle

A normal host waits briefly for the first tree before displaying a fallback.
A deferred host starts the engine with no window. `open()` shows a window,
`hide()` removes it while keeping the host, fonts, GPU state and latest tree,
and another `open()` can show it again. Hiding keeps the transport alive.
The driver receives exit information through `onExit` and closure through
`onClose`. Native closure unmounts the React root once and runs effect
cleanup. The optional `createApplication` registry in Bun owns one transport
per named regular window, asks for close consent and coordinates quit.
A primary instance holds a SQLite write transaction for process ownership.
macOS and Linux deliver arguments over a private Unix socket. Windows
uses a separate SQLite database under the current user's local profile.
The primary claims a request before invoking app code and acknowledges
it only after the callback succeeds.

Each host negotiates its own desktop request channel. Replies carry a
request ID scoped to that process. The driver validates them separately
from tree events. The Rust event loop dispatches requests on the UI thread.
File choosers can wait for a person without blocking another host or
stopping rendering. Linux portals, macOS menus and status items, Windows
tray callbacks and global shortcuts use the existing host channels.
The Windows host handles native messages on the UI thread and restores
taskbar progress when Explorer recreates a window's button. A menu
belongs to a single host, so the active window receives its own commands.

A confirmation belongs to one regular window. File, confirmation and
capture pickers share its busy state. The host releases the window borrow
before waiting for a choice. The driver keeps a bounded set of notification
callbacks keyed by request ID and only dispatches actions from the accepted
menu revision. It shares one idle guard across concurrent jobs.

On macOS the UI thread owns a single backdrop per window. A root
`veil` material on macOS 26 or later puts an autoresizing
`NSGlassEffectView` below the input view and any embedded web content.
The host removes it on a material change or window teardown. Other
materials use sumi's behind-window blur. Reduce Transparency restores the
solid fallback on the next render. See [macOS glass](metal.md#glass-macos).

Linux publishes its incremental accessibility tree through AT-SPI.
On macOS and Windows, sumi owns the platform adapter. While a client is
active, the host renders the complete tree with the same roles, field
state and text runs. Both paths dispatch actions through the host's
existing focus, edit and press handlers.

A host subscribes to sumi display, sleep and wake notifications once for
its driver loop. The subscriptions survive a deferred hide and end with the
loop. The driver can read and change a regular window's outer frame in
display-local coordinates. The host fits the frame to an available work
area on each request. Frame changes on AppKit and Win32 can synchronously
deliver window events, so the host releases the sumi window borrow before
invoking those native setters. X11 requests run while the borrowed XCB
connection is live.

On Linux a host may create a Wayland layer or session-lock surface. Each
targets one output. A lock surface requires an explicit `unlock()`. A host
exit alone leaves the session locked. The optional `shell.toplevels`
capability enables compositor window tracking and commands. Embedded
surfaces use their own producer connection and frame protocol. See
[Metal](metal.md) for platform requirements and fallbacks.

## Development and distribution

The [launcher](../packages/mirin-metal/src/cli.ts) runs the Bun entry
point with production React by default and can reuse a cached bundle.
`--dev` runs source with development React. The application supplies a
compatible host binary. The [release workflow](../RELEASING.md) verifies a
source archive that builds the host offline.

`mirin-metal build` compiles an app for the current machine and places the
supplied host beside the standalone driver. The [desktop guide](metal/desktop.md)
covers the resulting layout, platform integration and update staging.
The compiler embeds the app ID. The Bun driver authenticates the update
manifest and checks the artifact before a matching packaged application
can install it. Version 2 replaces only the driver on Linux or Windows and
pins the existing host digest. Version 3 exchanges complete app directories
on macOS or Linux. Both paths recheck the files after explicit quit consent,
keep the previous build and attempt rollback on a failed launch.

For automated checks use the host's simulation channel. Set
`MIRIN_METAL_CHECK=1` for deterministic interactions and wait for the
`settled` event before checking layout. The engine gates in
[Metal section 6](metal.md) compare hosts across the same scenes.
