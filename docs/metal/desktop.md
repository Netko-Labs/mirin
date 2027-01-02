# Desktop services

The desktop APIs are available in the alpha. Pair a driver with the
host built from the same checkout. The [protocol](../metal.md) negotiates
desktop version 1. A version identifies the message format. An individual
operation can still be unavailable on the current system.

## Run the editor

Build the host as described in [Getting started](../getting-started.md).
From the repository root run

```sh
bun packages/metal/demo/editor.tsx
```

Two windows open. Type into one, press **Quit** and check that both
windows stay open. Choose **Keep editing** or **Discard and close**.
**Open** creates another document. **Save** writes the current file after
checking for outside changes. **Save As** asks for a destination. Each save
writes a temporary sibling before replacing the file. A newer draft stays
unsaved. The demo accepts UTF-8 text up to 1 MiB. Pass a path or local file
URL to open another file in the running app.

Use **Edit** or right-click to undo and redo changes. Try Command-Z and
Command-Shift-Z on macOS or Ctrl-Z and Ctrl-Shift-Z on Linux and Windows.
**Revert** prompts in the current window. The other window remains usable.
Set `MIRIN_EDITOR_RECOVER=1` to reopen an unsaved draft once if its native
host fails. Recovery keeps the draft in the running Bun process and cannot
survive a driver exit.

Press **Read only** to lock one document. Select and copy text, try typing
or pasting, then turn the toggle off to resume editing. On macOS the
checked **View → Read Only** command uses Command-Shift-R. The lock applies
to user edits. The app can still replace the document's controlled value.

Open **Window** in either editor. Move or resize it, choose **Remember**,
then **Center** and **Restore**. After a restart the editor applies the
frame to the same window in opening order. **Forget** removes just that
preference. The file is `window-<number>.json` under `appPaths(appId).config`
and contains only the display ID and rectangle. **Pin** requests a position
above other windows for this session. **Next display** centers the window
on the next display when there is more than one.

## Window ownership

```tsx
import { createApplication, render, Text } from "@mirinjs/metal";

const app = createApplication({ binaryPath, appId: "dev.example.notes" });
const main = app.open("main", {
  title: "Notes",
  beforeClose: async (reason) => confirmIfDirty(reason),
});
render(<Text>Notes</Text>, main);
const locations = await main.desktop.displays();
```

Each regular window owns a native host. `app.open` requires a unique name.
`app.list()` returns names in opening order and `app.get(name)` returns the
host until it exits. Deferred windows and shell surfaces still use
`spawnNativeHost` directly. Use `await host.desktop.confirm(message, detail)` to ask for a decision in
one regular window. Each host owns its own prompt. Other document windows
stay interactive. This does not establish arbitrary child window ownership.

- `app.close(name)` and OS close requests share one pending decision.
  Return true from `beforeClose("close")` to close. An exception rejects
  an explicit close. Direct `host.close()` bypasses this check.
- `app.quit()` first waits for any single-window close already in progress.
  It then asks each remaining window for `beforeClose("quit")`. A veto
  keeps those windows open. A field edit received during or after a
  window's decision invalidates the pending approval. The application
  must coordinate other changes to its own data during confirmation.
- Successful quit waits for host exits, prevents new windows and leaves
  the Bun process to complete any other work. Release any instance lock
  and other long-lived resources. Do not wait on a new close or quit
  from inside a close decision.

## Desktop methods

The [typed services](../../packages/metal/src/desktop.ts) live on
`host.desktop`. Each call returns a promise except the subscription
methods, which return an unsubscribe function.

| Methods | Behavior and requirements |
| --- | --- |
| `focus()`, `minimize()`, `toggleZoom()`, `toggleFullScreen()` | Request a native window action. A regular window must be visible. Compositor policy determines the result. |
| `displays()` | Snapshot of display IDs, bounds and work areas. Scale can be null on other displays. |
| `windowBounds()`, `setWindowBounds(bounds)` | Read or place the outer frame, including decorations. See [Window placement](#window-placement). |
| `setAlwaysOnTop(enabled)` | Request a floating or ordinary stacking level for a visible regular window. |
| `onDisplayChange(listener)` | Receive a display ID and change kind. Call `displays()` to refresh the snapshot. |
| `onSystemSleep(listener)`, `onSystemWake(listener)` | Observe sleep and wake notifications on this host. The OS controls their timing. |
| `readText()`, `writeText(text)` | Read and write text on the system clipboard. Wayland can require a focused window. |
| `readHTML()`, `writeHTML(html, text)`, `readImage()`, `writeImage(png)` | [Formatted clipboard](clipboard.md) with a text fallback and bounded PNG data. Treat incoming content as untrusted. |
| `confirm(message, detail?)` | Show an OK and Cancel prompt in the requesting window. Only OK returns true. |
| `openDialog({directory, multiple})` | Both options default to false. Returns an array of absolute paths or null on cancellation. |
| `saveDialog({directory, name})` | Supply an absolute starting directory and a plain filename. Returns one path or null. The caller writes the file. |
| `openExternal(url)`, `openPath(path)`, `revealPath(path)` | Open a credential-free HTTP or HTTPS URL, open an absolute local path with its handler, or reveal it in the file manager. Only submit destinations the user means to open. |
| `notify(title, body, onActivate?)` | Submit a notification. Delivery depends on user settings. macOS requires a bundle and Windows needs an app ID. The optional callback runs once on activation. |
| `idleSeconds()`, `watchIdle(seconds, listener)` | Observe time since user input on macOS, Windows or X11. Await the unsubscribe function. See [Background jobs](#background-jobs). |
| `withIdleSleepPrevented(job)` | Hold an idle guard while the job runs and release it when all jobs finish. |
| `powerMode()`, `preventIdleSleep(enabled)` | Query unknown, lowPower, balanced or highPower. Request idle inhibition for a running task. Release it in a finally block. The guard belongs to the host. |
| `setApplicationMenu(menus)`, `onApplicationMenu(listener)` | Replace this host’s menu and keyboard shortcuts. The listener gets the selected command ID. Pass an empty array to restore the original menu. |
| `popupMenu(items, {x, y})` | Show a native menu at a point of the window on macOS. See [Native menus at a point](#native-menus-at-a-point). |
| `setTray({title, icon, tooltip, menu})`, `onTray(listener)`, `onTrayQuit(listener)` | On Linux supply a theme icon for [StatusNotifierItem](https://specifications.freedesktop.org/status-notifier-item/latest-single/) using the [KDE watcher](https://raw.githubusercontent.com/KDE/kstatusnotifieritem/master/src/kstatusnotifieritem.cpp). On macOS supply an SF Symbol such as `doc.text`. Unknown symbols show the title. Windows uses a stock icon and tooltip. Activation emits a click. Pass null to remove. Use `menu: true` to offer [Show and Quit](tray.md). |
| `setGlobalShortcuts(keys)`, `onGlobalShortcut(listener)` | Replace up to 64 shortcuts with unique IDs and descriptions. Activation delivers the ID. Pass an empty array to unregister. Linux uses the GlobalShortcuts portal. macOS and Windows require explicit triggers. |
| `setBadge(count)` | Display an integer count on the macOS Dock or Linux Unity launcher. Pass null to clear. Other desktops return an error. |
| `shareWindow()` | The [macOS 14+ picker](sharing.md) returns a session with `frame()` and `stop()`, or null on cancellation. |
| `setProgress(value)` | Draw progress on a visible Windows taskbar button, the macOS Dock icon or a Linux Unity launcher with a matching application ID. Supply a fraction from 0 to 1 or null to restore the previous state. |
| `captureScreenshot()` | Request an interactive still through the macOS selection tool or the Linux Screenshot portal v2 or later. Returns a local path or null on cancellation. |

On macOS, use Space to switch between a region and a window, or Escape to
cancel. A clipboard-only selection can also return null. The app owns the
returned PNG and its private temporary directory. Remove both when finished.
The OS may require screen recording permission. Test cancellation before
selecting a window with non-sensitive content.

Global shortcuts belong to one host. On Linux check the trigger label
returned by the desktop. On macOS use a chord such as `Ctrl+Shift+K`.
Include Ctrl, Cmd (Super) or Alt (Option), optionally Shift, and a letter,
digit, F1 through F20, arrow, Return, Tab, Space, Backspace, Escape, Home,
PageUp, Delete, End or PageDown. Letters and digits refer to US ANSI key
positions. A conflict returns `unavailable` and keeps previous bindings.

On Windows include Ctrl or Alt, optionally combined with Shift. Choose a
letter, digit, F1 through F24 except F12, or a named key from the list
above. Windows logo combinations are unavailable. Holding a key does
not repeat the action. A failed registration keeps the previous set.

The Windows tray accepts `information`, `warning`, `error`, `question` and
`shield`. Other names use the standard application icon. A missing tooltip
defaults to the title. The host fits the tooltip into 127 UTF-16 units and
handles mouse and keyboard activation. The taskbar needs a regular window.
The host registers the tray icon again and restores progress when Explorer
recreates the button.

### Window placement

```ts
const desktop = main.desktop;
const previous = await desktop.windowBounds();
await desktop.setWindowBounds({ ...previous, x: 80, y: 80 });
await desktop.setAlwaysOnTop(true);
// When the user finishes working with this window
await desktop.setAlwaysOnTop(false);
await desktop.setWindowBounds(previous);
```

`DesktopWindowBounds` contains a nonnegative safe integer `displayId`,
`x` and `y` measured from that display's top-left corner, and `width` and
`height` including the window frame. Use logical pixels. Coordinates
range from −1,000,000 to 1,000,000 and dimensions from 1 to 16,384.
A display's work area can have a global origin. Subtract the display's
`x` and `y` from the work area origin before using it for placement.

The host fits the request inside the current work area of the target.
A disconnected display falls back to the window's current display, then
the primary display. Windows can have minimum sizes, and a window manager
can adjust a move after acknowledging it. Read the frame again after layout
to see the result. Exit full screen before changing placement or pinning.
Restore a maximized window before moving it. Hidden hosts, layer surfaces
and lock surfaces reject placement.

- macOS uses the AppKit window frame and floating level.
- Windows converts to the target monitor's physical pixels using its DPI.
  Cross-target builds and coordinate tests pass. Check native behavior on
  a Windows machine before relying on mixed-DPI moves.
- X11 uses the screen exposed by the backend, which can span monitors.
  One window cannot move between X roots. When available the host uses
  the window manager's frame extents and [EWMH](https://specifications.freedesktop.org/wm/latest-single/)
  requests. A bare X server can move and resize a window but lacks pinning.
- On ordinary Wayland toplevels the host returns `unsupported` for these
  operations. The compositor controls positioning and stacking.

`onDisplayChange` delivers `{kind, id}` with the kind `added`, `removed` or
`changed`. The host forwards the display changes its backend observes, such
as a new size or refresh interval. Sleep and wake listeners take no arguments.
Each subscription returns an unsubscribe function. These notifications are
per host, including deferred hosts. Use one host for app-wide handling.
Save important work as it changes since sleep may occur before a callback
finishes.

### Background jobs

Run `bun packages/metal/demo/background.tsx`. Start the job and hide
the window. Show it from the tray while it runs, cancel it, then quit from
the tray. A successful hidden job requests a notification. A notification
click reopens the same host. OS policy can still suppress a submitted
notification. Only the 64 latest actionable requests on a live host retain
callbacks. Exiting the host drops them.

`await desktop.watchIdle(60, callback)` delivers the initial state and
changes across the one-minute threshold. It samples once a second while
subscribed. A temporarily lost sample produces null. Call the returned
function to unsubscribe. Wayland sessions do not expose session-wide idle
time through this method. A manual `preventIdleSleep(true)` outlives scoped
jobs until paired with `preventIdleSleep(false)`.

### Native application menus

```ts
const unsubscribe = main.desktop.onApplicationMenu((id) => {
  if (id === "quit") void app.quit();
  if (id === "save") saveCurrentDocument();
});
await main.desktop.setApplicationMenu([
  { label: "Notes", items: [
    { type: "command", id: "quit", label: "Quit Notes", shortcut: "Cmd+Q" },
  ] },
  { label: "File", items: [
    { type: "command", id: "save", label: "Save", shortcut: "Cmd+S" },
  ] },
]);
```

Install the menu on each document host. The first group is the macOS
application menu. Each of up to 16 groups contains 1 to 64 items. Use
`{ type: "separator" }` between commands. A command can be `checked` or
`disabled`. Its unique ID takes 1 to 64 ASCII letters, digits, underscores
or hyphens. Labels take up to 256 UTF-8 bytes. Optional shortcuts use
`Cmd+` or `Cmd+Shift+` followed by one uppercase letter or digit, once per
menu bar. The same shortcut uses Ctrl on Linux and Windows. Windows uses
the regular window’s native menu. On X11 a compatible desktop can import
the menu. Shortcuts work independently of the Linux menu service. Keep
in-window controls available. Call `unsubscribe()` to detach the handler.

In React, send a menu that follows state from `useLayoutEffect`. `useEffect`
runs after the commit, and a shortcut pressed in between still meets the old
menu's `disabled` and is lost.

### Native menus at a point

```tsx
<View
  onContextMenu={async ({ x, y }) => {
    const menu = desktop.popupMenu(
      [
        { type: "command", id: "open", label: "Open", shortcut: "Cmd+O" },
        { type: "separator" },
        { type: "submenu", label: "Move to", items: [{ type: "command", id: "work", label: "Work" }] },
      ],
      { x, y },
    );
    const id = await menu.chosen;
  }}
/>
```

`chosen` is the ID of the chosen command, or null when the menu closed
without one. `update(items)` replaces the rows while the menu shows, for
what arrives late. `close()` puts it away. A newer menu closes an older one.

Items are commands, separators, headers and submenus, at most 512 in all and
four levels deep. IDs follow the application menu's rules and are unique in
the whole menu. A shortcut is one printable character after any of `Cmd+`,
`Ctrl+`, `Alt+` and `Shift+`, in that order. It is shown beside the label and
works only while the menu is open.

The window keeps drawing while a menu is open. Requires a macOS host that
announces `popupMenu`. Elsewhere `chosen` rejects with `unsupported`, and the
app draws a menu of its own.

### Availability and cancellation

Linux also uses desktop portals for file selection, opening, notifications
and idle inhibition. The session bus needs the corresponding portal backend.
An X11 chooser uses the requesting window ID. On Wayland the chooser opens
without an exported parent. A host accepts one file or screenshot chooser
at a time. Other windows can still open their own choosers. The portal's
explicit cancel result maps to null. A backend may report a window
dismissal such as Escape as a failure instead.

`DesktopError.code` distinguishes `unsupported`, `invalid`, `unavailable`,
`failed`, `timeout` and `protocol`. A timeout stops waiting for the response.
An OS action may already have taken effect. Avoid automatically replaying it.

## Identity and launches

`appPaths(appId)` returns absolute data, config and cache paths without
creating directories. Use a stable reverse-domain app ID throughout.
`await requestSingleInstance(appId, onLaunch)` returns an
owner lock or null when the primary has acknowledged a second launch.
The primary handles its initial arguments itself. Later launches provide
`{args, cwd}` from the other process. Validate those arguments before
using them. Messages are limited to 64 KiB. A five-second acknowledgement
timeout can occur after delivery, so do not resubmit on timeout.
Call `await lock.release()` at shutdown.

macOS and Linux use a private Unix socket. Windows uses a SQLite mailbox
under the user's local profile. Arguments briefly reach disk. Do not pass
secrets. The working directory must be a local, drive-absolute Windows
path. The primary claims each message before invoking application code.
An interrupted callback is never replayed.

For a packaged app, read `getLoginItem(appId)` and call
`setLoginItem(appId, enabled)` only in response to an explicit preference.
See [distribution](distribution.md) for the macOS, Windows and Linux
requirements, bundled resources, file associations and URL handlers.

## Build a standalone app

From the repository root, after building the host, run

```sh
bun packages/metal/src/cli.ts build packages/metal/demo/editor.tsx \
  --id dev.netko.mirin.editor \
  --host crates/mirin-metal/target/debug/mirin-metal-host \
  --out dist/Editor.app
```

Use a new output directory for each build. The driver embeds Bun, uses
production React and can call `packagedHostPath()` to locate the adjacent
host. Pass `--version 0.2.0` to name the release. The app reads it with
`packagedVersion()`. Pass `--resources <directory>` to bundle files and use
`packagedResourcePath("images/icon.png")` with `Bun.file`. The compiler sets `process.env.MIRIN_METAL_PACKAGED` to `"1"` in
the compiled code. Only compiled assets and the supplied host travel with
the app. Use the native build for the current OS and architecture.

- macOS requires a `.app` path and uses the system codesign tool to seal
  the local bundle with an ad hoc signature. Distribution signing and
  notarization remain the publisher's responsibility.
- On Linux launch `dist/Editor.app/app`. The directory also contains
  `dev.netko.mirin.editor.desktop` with the executable's absolute path.
  Build at the planned installation location. Optional `--scheme my-notes`
  and `--mime text/plain` add handlers to the entry. An installer must install
  it. The editor accepts only file arguments. A custom scheme requires
  an app handler that validates incoming URLs.
- Windows targets use `app.exe` and `mirin-metal-host.exe`. The Windows CI
  job exercises packaged launches and driver updates. Interactive tray,
  shortcut and taskbar behavior still needs a Windows desktop check.

## Keep an app up to date

`createUpdater` checks for a signed release, downloads it and waits. Your app
draws the button and decides when to restart.

```tsx
import {
  createApplication,
  createUpdater,
  githubReleases,
  Text,
  useUpdater,
  View,
} from "@mirinjs/metal";

const app = createApplication({ binaryPath, appId: "dev.netko.mirin.editor" });
const updater = createUpdater({
  appId: "dev.netko.mirin.editor",
  manifestUrl: githubReleases("example/editor"),
  publicKey: "…",
  quit: app.quit,
});

function UpdateButton() {
  const status = useUpdater(updater);
  if (status.kind !== "ready") return null;
  return (
    <View onPress={() => void updater.restart()}>
      <Text>Restart to update to {status.release}</Text>
    </View>
  );
}
```

Also call `rollBackFailedUpdate` in the entry file, so the app
[goes back when a new release crashes](#go-back-when-a-new-release-crashes).
[Publish on GitHub Releases](#publish-on-github-releases) has the other half.

| `status.kind` | Meaning |
| --- | --- |
| `unsupported` | A development run, or a build without `--version`. It never checks |
| `current` | Nothing newer. `checkedAt` is null before the first check |
| `checking`, `downloading` | At work. `share` goes from 0 to 1 |
| `ready` | Downloaded and verified. `restart()` installs it |
| `installing` | The app is closing for the restart |
| `undone` | That release crashed and the app went back. `retry()` takes it again |
| `failed` | `during` says whether the check or the installation failed |

- The first check runs 30 seconds after the start, the next ones every 4
  hours. Set `checkEvery` in milliseconds, or to null to check only when
  `check()` is called.
- At the first check the replaced version is deleted, which ends the trial.
  Give `isWorking` if 30 seconds of running isn't proof enough for your app.
- `quit` closes the windows and returns true, or returns false to stay open.
  Release a single-instance lock there too. If the swap fails after that,
  the version that was running starts again.
- A release that waits for its restart stays `ready` while a newer one downloads.

The sections below describe the functions underneath, for an app that needs
another flow.

## Diagnostics and signed updates

Use the opt-in [event timeline](diagnostics.md) to inspect a control by
test ID, its bounds and its latency to a subsequent host frame. A local
reporter, `attachCrashReporter(host, {appId, appVersion, maxReports})`, resolves on
host exit. A normal or intentional close returns null. Unexpected native
exits produce a private JSON file in the app data directory containing
app identity, app version, host version when announced, time, OS, architecture, exit code and signal. Retention
defaults to 10 and allows 1 to 100. The SDK does not upload reports.

`checkForUpdate({appId, currentRelease, manifestUrl, publicKey, maxBytes})`
checks one HTTPS manifest. Pin the raw Ed25519 public key as canonical
base64 and the installed release in the build. A manifest is a
JSON object with exactly `payload` and `signature`, each canonical base64.
Sign the decoded UTF-8 payload bytes. A version 1 payload contains exactly
`version` (1), `appId`, `platform`, `arch`, `release`, `size` in bytes,
`sha256` in lowercase hex and the HTTPS artifact `url`. Platform and
architecture must match Bun's `process.platform` and `process.arch`.

A verified release at or below the installed number returns null.
A newer release exposes `release`, `size`, `sha256` and `stage()`.
Calling `stage()` streams and verifies the artifact in the private app
cache. The manifest limit is 16 KiB. The default download limit is
256 MiB and can be set up to 2 GiB. Up to five redirects are followed, each
over HTTPS. Content encodings other than identity are refused. A download gets two minutes plus the time
its size takes at 50 KB/s. `stage(onProgress)` reports `{received, total}`
in bytes. A version 1 manifest supports staging only. The publisher owns
the feed, installer and staged file cleanup.

### Install after the app agrees to quit

Versions 2 to 5 add fields to the common payload above. A matching app
built with `mirin-metal build` can expose `installAndRestart` for a supported
release. A development script can only stage the download. Build the higher
release number into the new driver and keep the same application ID.
After the user chooses to install, let every window decide whether it can
close. Release any single-instance lock only after the windows agree.

```ts
if (candidate?.installAndRestart) {
  await candidate.installAndRestart(async () => {
    if (!(await app.quit())) return false;
    await lock.release();
    return true;
  });
}
```

A veto returns false. The updater verifies the replacement again after
approval, then restarts without launch arguments. A launch failure triggers
rollback. A crash after a successful launch needs
[the next section](#go-back-when-a-new-release-crashes) or manual recovery.
Keep the previous build until startup checks pass, then call
`removePreviousVersion(appId)` to delete it with its downloads. It works for
whole application releases on macOS and Linux and resolves to false when
nothing is left. Installation never overwrites an existing backup, so the
next update is refused until the previous one is gone.

### Go back when a new release crashes

A whole application release on macOS or Linux can return to the version it
replaced. Make this the app's entry file, so that a crash while the rest
loads counts too.

```ts
import { rollBackFailedUpdate } from "@mirinjs/metal";
import { APP_ID, RELEASE } from "./release.ts";

await rollBackFailedUpdate(APP_ID, RELEASE);
await import("./main.tsx");
```

```mermaid
flowchart LR
  A[Update installed] --> B[First start: on trial]
  B -- removePreviousVersion --> C[Kept]
  B -- exit code 0 --> D[Next start: a new trial]
  B -- crash, kill or another exit code --> E[Next start: swap back, run the old version]
```

An app that calls it must also call `removePreviousVersion` once the new
version works, or a much later crash still goes back. It must end with
another code than 0 when it fails, for example when its host dies, and turn
SIGTERM into an orderly exit. A forced quit or a power cut during the trial
counts as a crash.

Going back checks the previous application's signature on macOS or its
layout on Linux, keeps the launch arguments and leaves the failed release in
`<app>.previous` until `removePreviousVersion`. If it isn't possible, the
reason goes to stderr and the app starts as it is. Files that the failed
release changed outside the bundle stay changed.

`checkForUpdate` still returns a release that failed on this device, with
`hasFailed` true. Skip it in automatic checks and let the person try it
again. A release that dies before its own JavaScript runs can't go back.
Neither can a driver-only release.

### Update just the driver on Linux or Windows

For version 2 use `kind` equal to `linux-driver` or `windows-driver` and set
`hostSha256` to the lowercase SHA-256 hex digest of the unchanged native
host. Publish the new compiled `app` or `app.exe` as the artifact.

- Linux checks the running executable against `/proc/self/exe`. It requires
  a non-root owner, a directory protected from writes by other users, hard
  links and Bun's `process.execve`. The backup is `app.previous`.
- Windows requires `app.exe` below the current user's profile on a fixed
  local drive. Paths must be shorter than 260 UTF-16 units and free of
  reparse points. The updater reserves `app.exe.updating`, renames the
  original to `app.exe.previous`, moves the verified driver into place and
  starts it before exiting. If interrupted, inspect both paths and restore
  the previous executable if needed before clearing the reservation.
  Replacing the Windows host still requires a separate installer.

### Update the driver and native host on macOS or Linux

Build the new application on the target OS and architecture. After any
distribution signing, prepare a version 3 release in a new directory
outside the application.

```sh
bun packages/metal/src/cli.ts pack-update dist/Editor.app \
  --id dev.netko.mirin.editor --release 42 \
  --url https://updates.example.org/editor/42/application.bin \
  --out dist/release-42
```

Upload `application.bin` at that URL. Sign the exact bytes of
`payload.json` offline with the publisher's Ed25519 key. Publish the
base64 payload and detached signature in the manifest described above.
`pack-update` never takes a private key or publishes files.

Version 3 uses `kind: "bundle"` and `sizes`, an array of positive byte
lengths that sum to `size`. The binary concatenates the driver and host,
followed on macOS by `Contents/Info.plist` and
`Contents/_CodeSignature/CodeResources` (at most 1 MiB each). Only the
builder's exact directory layout is supported. No download chooses a file
path. Linux keeps the installed desktop entry and its absolute launch path.
A change to that entry requires a separate installation step.

On macOS the updater checks both bundles with `codesign`, verifies the app
ID and executable name, and requires the same Apple-anchored signing team
for team-signed builds. Local ad hoc builds accept only ad hoc replacements.
The release still requires an Ed25519 signature. See Apple's
[code signing requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/).

The app directory and its parent must belong to the non-root user running
the app and deny group and other writes. Use a private install directory,
for example `~/Applications` on macOS. The Mac's own `/Applications` is the
one exception: its administrators can write there, so an app that such a
user installed updates in place. Any other system-wide installation needs a
separate installer. The updater reserves `<app>.previous/<app>`, checks
the prepared files before and after quit consent and exchanges directories
atomically. This needs Bun FFI and `process.execve` plus filesystem support
for `renamex_np` on macOS or glibc `renameat2` on Linux. A successful
exchange leaves the previous application inside the reserved directory.

### Update a macOS application that carries its own files

An app with resources, frameworks or a nested app doesn't fit version 3's
four files. Pack it as a version 4 release after signing it.

```sh
bun packages/metal/src/cli.ts pack-update dist/Editor.app \
  --id dev.netko.mirin.editor --release 42 --kind tree \
  --url https://updates.example.org/editor/42.json \
  --out dist/release-42
```

Upload `index.json` at that URL and every file in `objects/` to `objects/`
beside it. Upload the objects first, then the index, then the signed
manifest. Objects never change once published, so releases can share the
folder and only new ones need an upload. The command rebuilds the app from
the objects and checks its signature before it finishes.

Version 4 uses `kind: "tree"`. `size`, `sha256` and `url` describe the index
(at most 4 MiB), a JSON object with exactly two lists.

| List | Entry |
| --- | --- |
| `files` | `path`, `size`, `sha256`, `executable` and `object`, the `size` and `sha256` of the Zstandard-compressed content |
| `links` | `path` and its relative `target` |

`stage()` hashes the installed app and downloads only content it doesn't
hold, wherever that content sits in the bundle. An interrupted download
keeps the files it verified. `maxBytes` bounds the whole application.
Installation copies unchanged files from the installed app, which shares
their storage on APFS, and then follows the version 3 steps above.

Paths are printable ASCII inside `Contents/`, unique without regard to case.
A link stays inside the bundle and nothing is written through one. The
result must match the index exactly: contents, modes, links and folders,
with nothing extra. Extended attributes are not carried, so sign code that
isn't Mach-O as a resource. Versions before `@mirinjs/metal` 0.1.0-alpha.5
refuse a version 4 manifest.

### Publish on GitHub Releases

Three commands take an app from source to an update on people's machines.
You need a public repository and the [GitHub command line](https://cli.github.com),
signed in. macOS only for now.

1. Make the signing key, once per app. Put the printed `publicKey` in
   `createUpdater`.

   ```sh
   mirin-metal keygen --id dev.netko.mirin.editor
   ```

2. Build with a version. The app then knows which release it is. Sign it with
   your Developer ID if you have one.

   ```sh
   mirin-metal build src/app.ts --id dev.netko.mirin.editor --version 0.2.0 \
     --host <binary> --out dist/Editor.app
   ```

3. Try the build, then publish it.

   ```sh
   mirin-metal release dist/Editor.app --id dev.netko.mirin.editor --github example/editor
   ```

`release` packs and signs the app, uploads it to a draft named `v0.2.0` and
publishes the draft once it is whole. It stops before touching GitHub if the
version isn't newer than the latest release, or if another key signed that one.

| Option | Use |
| --- | --- |
| `--draft` | Leave the draft open. Another machine can add its platform, and the last one leaves this out |
| `--notes <file>` | Release notes. GitHub writes them from the commits otherwise |
| `--commit <hash>` | What the new tag points at. The default branch otherwise |
| `--key <file>` | A key from `keygen --out <file>` |

**Back up the key.** Without it, installed copies can never update again. On
macOS it lives in the login Keychain. This copies it, ready for a password
manager.

```sh
security find-generic-password -s "Mirin update signing key" -a dev.netko.mirin.editor -w | pbcopy
```

A build server reads the same text from the `MIRIN_UPDATE_KEY` variable.

The app side is `manifestUrl: githubReleases("example/editor")`. GitHub's
latest release leaves out drafts and releases marked as a pre-release, so
publish an alpha as a normal release. Each platform has its own signed
manifest, `latest-<platform>-<arch>.json`.

Versions follow [semantic versioning](https://semver.org) without build
metadata: `0.2.0-alpha.2` comes before `0.2.0`. Any version is newer than any
number, so an app that counted its releases can move to versions.

Version 5 uses `kind: "pack"`. The file holds version 4's index, then each
object once, in the order the index first names them. `size` and `sha256`
describe the index. Any HTTPS server works if it answers `Range` requests
with 206. For another host, run `pack-update --kind pack` with a version and
the file's `--url`, sign the exact bytes of `payload.json` and upload the
manifest last. Versions before `@mirinjs/metal` 0.1.0-alpha.7 refuse a version 5
manifest.
