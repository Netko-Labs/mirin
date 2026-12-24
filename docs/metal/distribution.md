# Standalone distribution

Build on each target OS with the host for that OS and architecture.
Use a fresh output directory and one stable reverse-domain ID for the
build, single-instance listener, preferences and update manifests.

```sh
mirin-metal build src/main.tsx --host ./mirin-metal-host \
  --id com.example.notes --name "Example Notes" --out dist/Notes.app \
  --resources assets --scheme example-notes --extension txt --mime text/plain
```

Only the entry, host, ID and output are required. Display names allow
letters, digits, spaces, dots and hyphens. A document extension is a
single lower-case suffix without a leading dot. On Linux an extension
requires a MIME type. Set only the associations your app can handle.
Building never installs an app, selects a default handler or enables
login launch.

## Compile ahead of time

`--aot` has Bun compile the driver to machine code when you build, so the app
starts and answers without a JIT warming up. It needs Bun 1.5, where it is
experimental. The race app of 2,500 cards, packaged on Linux x64:

| | default | `--aot` |
| --- | --- | --- |
| Whole tree at the host after launch (median of 15) | 58 ms | 32 ms |
| Executable | 162 MB | 76 MB |

Try the built app before you ship it, because three things differ:

- `Object.prototype`, `Array.prototype`, `Promise` and the other built-ins are
  read-only. A dependency that patches one throws a `TypeError`.
- Code made at run time (`eval`, `new Function`) runs in the interpreter.
- Breakpoints aren't available.

## Read bundled files

```ts
import { packagedResourcePath } from "@mirinjs/metal";

const text = await Bun.file(packagedResourcePath("help/intro.txt")).text();
```

Put only public assets in the selected directory. The compiler embeds
a snapshot in the driver. Anyone with the app can read those files.
Use slash-separated relative names, including the original case. Missing
names, traversal and absolute paths fail without consulting the working
directory. The path is for Bun's embedded filesystem. Pass file contents
to APIs outside the driver that do not understand Bun paths.

The builder rejects hidden entries, links, non-regular files, ambiguous
case or Unicode names, non-portable path components, and output inside
the resource tree. Each build can include up to 4,096 files totalling
256 MiB. Keep source files stable during a build.

## Install and handle launches

Always validate the scheme, host, path and action of incoming URLs. Treat
file paths as untrusted input even when they came from the system.
Process the initial command-line arguments in the primary and register
`requestSingleInstance(id, onLaunch)` early. The callback receives
`{ args, cwd }`. A secondary returns null after successful delivery.
See [desktop services](desktop.md#identity-and-launches).

- **macOS** builds a locally signed `.app` with the identifier, display
  name and optional document and URL types in Info.plist. When an
  association is present, the matching single-instance owner also receives
  Finder open events through `onLaunch`, including the initial event on
  cold start. Files arrive as absolute local paths and custom URLs as
  strings. The driver accepts up to 256 files and 64 KiB per event from
  the current user. macOS sends events to the bundle executable. The
  non-UI CoreServices listener is independent of the AppKit window host
  and ends on lock release. Use the app bundle for Finder launches.
  Distribution signing and notarization remain publisher steps.
- **Linux** emits an ID-named desktop entry with the launcher's absolute
  path. Build at the final location and install that entry with the
  application's installer. File arguments may arrive as `file:` URLs.
- **Windows** produces `app.exe`, `mirin-metal-host.exe` and an optional
  installer recipe, `setup.iss`. Compile the recipe with
  [Inno Setup](https://jrsoftware.org/ishelp/topic_registrysection.htm)
  after checking version and publisher settings. Running the installer
  creates a per-user Start menu shortcut with the app ID and advertises
  the selected types through private ProgIDs and
  [registered application capabilities](https://learn.microsoft.com/en-us/windows/win32/shell/default-programs).
  Windows chooses handlers according to the user's defaults. The portable
  binaries alone make no registry changes on launch.

## Login preference

Read `getLoginItem(id)` and call `setLoginItem(id, enabled)` only after
the user chooses a preference. Both require the exact compiled app ID.
Use the final installation location before enabling startup.

- macOS 13 and newer use the signed bundle's `SMAppService.mainAppService`.
  Pending or revoked consent reads as disabled. Enabling a pending item
  asks the caller to direct the user to System Settings.
- Linux uses the current user's XDG autostart directory.
- Windows requires a local installation under the user's profile and a
  quoted executable path shorter than 260 UTF-16 code units. The getter
  reports the per-user Run entry. Windows can independently suppress a
  registered item through Startup Apps. The API leaves that policy alone.

Windows and Linux reject conflicting entries, including an entry from
another installation using the same ID.

## Signed updates

Resources travel inside the executable and macOS associations travel
in the signed Info.plist. Whole-application updates retain the existing
fixed file list and reject additional loose files. Linux keeps the local
desktop entry and Windows driver updates leave the installer, shortcut,
associations and pinned host unchanged. Ship a new installer when these
must change. A macOS app that carries loose files, frameworks or a nested
app updates with `pack-update --kind tree`. See [signed updates](desktop.md#diagnostics-and-signed-updates).
