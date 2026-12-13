# Desktop services

The alpha implements these additions for owner review. Pair a driver with the
host built from the same checkout. The [protocol](../metal.md) negotiates
desktop version 1. A version identifies the message format. An individual
operation can still be unavailable on the current system.

## Run the editor

Build the host as described in [Getting started](../getting-started.md).
From the repository root run

```sh
bun packages/mirin-metal/demo/editor.tsx
```

Two windows open. Type into one, press **Quit** and check that both
windows stay open. Choose **Keep editing** or **Discard and close**.
**Open** creates another document. **Save as** takes a snapshot of the text,
asks for a destination and replaces the file only after writing a temporary
sibling. Edits made while the chooser is open stay unsaved. The demo
accepts UTF-8 text files up to 1 MiB. Run the same command with a file path
or local file URL to open it in the running app. On macOS the active
window's File menu uses the same actions as its toolbar. Try Command-N
to open a document and Command-Q to check the unsaved document prompt.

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
`spawnNativeHost` directly. There is no parent-child modality between hosts.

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

The [typed services](../../packages/mirin-metal/src/desktop.ts) live on
`host.desktop`. Each call returns a promise except the subscription
methods, which return an unsubscribe function.

| Methods | Behavior and requirements |
| --- | --- |
| `focus()`, `minimize()`, `toggleZoom()`, `toggleFullScreen()` | Request a native window action. A regular window must be visible. Compositor policy determines the result. |
| `displays()` | Snapshot of display IDs, bounds and work areas. Scale can be null on other displays. |
| `readText()`, `writeText(text)` | Access the system text clipboard without a focused input. Read returns null when there is no text. |
| `openDialog({directory, multiple})` | Both options default to false. Returns an array of absolute paths or null on cancellation. |
| `saveDialog({directory, name})` | Supply an absolute starting directory and a plain filename. Returns one path or null. The caller writes the file. |
| `openExternal(url)`, `openPath(path)`, `revealPath(path)` | Open a credential-free HTTP or HTTPS URL, open an absolute local path with its handler, or reveal it in the file manager. Only submit destinations the user means to open. |
| `notify(title, body)` | Submit an OS notification. Delivery depends on user settings. macOS requires a bundle and Windows needs an app ID. No action callbacks. |
| `powerMode()`, `preventIdleSleep(enabled)` | Query unknown, lowPower, balanced or highPower. Request idle inhibition for a running task. Release it in a finally block. The guard belongs to the host. |
| `setApplicationMenu(menus)`, `onApplicationMenu(listener)` | Replace the macOS menu bar for this host. The listener gets the selected command ID. Pass an empty array to restore the original menu. |
| `setTray({title, icon, tooltip})`, `onTray(listener)` | On Linux supply a theme icon for [StatusNotifierItem](https://specifications.freedesktop.org/status-notifier-item/latest-single/) using the [KDE watcher](https://raw.githubusercontent.com/KDE/kstatusnotifieritem/master/src/kstatusnotifieritem.cpp). On macOS supply an SF Symbol such as `doc.text`. Unknown symbols show the title. Activation emits a click. Pass null to remove. There is no tray menu. |
| `setGlobalShortcuts(keys)`, `onGlobalShortcut(listener)` | Replace up to 64 shortcuts with unique IDs and descriptions. Activation delivers the ID. Pass an empty array to unregister. Linux uses the GlobalShortcuts portal. macOS requires explicit triggers. |
| `setProgress(value)` | Draw progress on the macOS Dock icon or a Linux Unity launcher with a matching application ID. Supply a fraction from 0 to 1 or null to restore the previous state. |
| `captureScreenshot()` | Request an interactive still through the macOS selection tool or the Linux Screenshot portal v2 or later. Returns a local path or null on cancellation. There is no video capture. |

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
menu bar. Call `unsubscribe()` to detach the handler. Other hosts reject
installation with `unsupported`. Keep in-window controls available.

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

Packaged Linux apps can read `getLoginItem(appId)` and call
`setLoginItem(appId, enabled)` in response to an explicit preference.
These functions manage the current executable's XDG autostart entry.
They refuse to overwrite a different entry.

## Build a standalone app

From the repository root, after building the host, run

```sh
bun packages/mirin-metal/src/cli.ts build packages/mirin-metal/demo/editor.tsx \
  --id dev.netko.mirin.editor \
  --host crates/mirin-metal/target/debug/mirin-metal-host \
  --out dist/Editor.app
```

Use a new output directory for each build. The driver embeds Bun, uses
production React and can call `packagedHostPath()` to locate the adjacent
host. The compiler sets `process.env.MIRIN_METAL_PACKAGED` to `"1"` in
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
- Windows targets use `app.exe` and `mirin-metal-host.exe` and remain unverified.

## Diagnostics and signed updates

`attachCrashReporter(host, {appId, appVersion, maxReports})` resolves on
host exit. A normal or intentional close returns null. Unexpected native
exits produce a private JSON file in the app data directory containing
identity, version, time, OS, architecture, exit code and signal. Retention
defaults to 10 and allows 1 to 100. The SDK does not upload reports.

`checkForUpdate({appId, currentRelease, manifestUrl, publicKey, maxBytes})`
checks one HTTPS manifest. Pin the raw Ed25519 public key as canonical
base64 and the installed integer release in the build. A manifest is a
JSON object with exactly `payload` and `signature`, each canonical base64.
Sign the decoded UTF-8 payload bytes. The payload must contain exactly
`version` (1), `appId`, `platform`, `arch`, `release`, `size` in bytes,
`sha256` in lowercase hex and the HTTPS artifact `url`. Platform and
architecture must match Bun's `process.platform` and `process.arch`.

A verified release at or below the installed number returns null.
A newer release exposes `release`, `size`, `sha256` and `stage()`.
Calling `stage()` streams and verifies the artifact in the private app
cache. The manifest limit is 16 KiB. The default download limit is
256 MiB and can be set up to 2 GiB. Redirects and content encodings
other than identity are refused. A version 1 manifest supports staging
only. The publisher owns the feed, installer and staged file cleanup.

### Restart a Linux app with a new driver

For a driver-only release, sign a version 2 payload with the same fields
plus `kind` equal to `linux-driver` and `hostSha256` equal to the lowercase
SHA-256 hex digest of the unchanged `mirin-metal-host`. The artifact must
be the new compiled `app` executable for this app ID. Build its higher
release number into the new application. Use a separate installer when
updating the host, macOS bundle or Windows app.

Only a matching Linux app built with `mirin-metal build` exposes
`installAndRestart` for that payload. After the user chooses to install,
let every open window decide whether it can close.

```ts
if (candidate?.installAndRestart) {
  await candidate.installAndRestart(async () => {
    if (!(await app.quit())) return false;
    await lock.release();
    return true;
  });
}
```

The driver checks the running executable against `/proc/self/exe` and
requires a non-root owner, a directory protected from writes by other
users, hard links and Bun's `process.execve`. It verifies the host and
the new executable before and after the quit decision. A veto returns
false and leaves the current executable in place. On approval a rename
replaces the driver, then the process restarts with no launch arguments.
A failed exec restores the previous executable. A crash after a successful
exec requires manual recovery. Keep `app.previous` until the new build
has passed its startup checks. The publisher must archive or remove this
backup before another install. An existing backup is never overwritten.
