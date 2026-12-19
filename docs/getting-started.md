# Getting started with Mirin Metal

Use the Bun packages and Rust host from the same checkout. The alpha runs
on a Linux desktop with Wayland or X11 and a working Vulkan driver. CI also
builds and tests on Apple Silicon and Windows. See
[platform support](../packages/docs/content/docs/platform-support.mdx)
for checks that need a physical desktop.

## Prerequisites

Install Git, Bun 1.5.0, a recent stable Rust toolchain and a C/C++ compiler.
On Linux, install the development libraries for fonts, windowing and Vulkan.
The [quickstart](../packages/docs/content/docs/quickstart.mdx) includes
Ubuntu and Fedora package lists.

On macOS, use Xcode with the Metal Toolchain and a recent Rust toolchain.
The macOS engine uses APIs unavailable in Rust 1.96. If Xcode lacks its
offline shader compiler, add `--features sumi-platform/runtime_shaders` to
the host's Cargo build, check, Clippy and test commands.

## Build and run

From the repository root run

```sh
bun install --frozen-lockfile
cargo build --locked --manifest-path crates/mirin-metal/Cargo.toml --bin mirin-metal-host
cd packages/mirin-metal
bun demo/counter.tsx
```

Press **tap me** and check that the number increases. Close the window to
end the demo. The driver looks for the host under
`crates/mirin-metal/target/debug`. Pass an alternate binary as the first
argument to the counter if you use a different target directory or profile.

The demo runs directly from TypeScript. For the production React launcher,
run `bun src/cli.ts run demo/counter.tsx` from `packages/mirin-metal`.
The launcher can cache a bundle. Pass `--dev` before the entry path to
use development React.

## Try two windows

After building the debug host, run `bun demo/editor.tsx` from
`packages/mirin-metal`. Linux file selection needs a session bus and
an XDG FileChooser portal. See the [desktop guide](metal/desktop.md)
for file handling, single-instance launches, menus and packaging.
For tray actions, progress and a scoped wake guard, run
`bun demo/background.tsx`. Try native file transfers with
`bun demo/file-transfers.tsx`.

To run the native editor regression from the repository root, use

```sh
MIRIN_METAL_CHECK=1 MIRIN_METAL_TEST_HOST="$PWD/crates/mirin-metal/target/debug/mirin-metal-host" \
  bun test packages/mirin-metal/test/{editor-native,application-menu,packaged-native}.test.ts \
    packages/mirin-metal/test/{read-only-native,window-placement-native,event-timeline-native}.test.tsx
```

The packaged test builds a temporary driver and forwards file arguments
from a second process. On Windows set the two variables in PowerShell
and use the `.exe` host path. The Windows CI job includes launch, editor,
read-only field, UI Automation, window placement, packaging, frame
timing and driver update checks.

The placement test opens a real window, checks movement and resizing,
and reopens the editor using a private preferences directory. Run it in
an X11 session with Openbox, `xprop` and `MIRIN_REQUIRE_WM=1` to check
pinning, zoom, full screen and restoration against the window manager's
reported state. For a manual check, use **Window → Remember** on
a second monitor, quit, disconnect that monitor and relaunch. The title
bar should remain reachable. Choose **Forget** to clear the preference.

## Explore the components

From the repository root run

```sh
cd packages/mirin-metal-ui
bun gallery/main.tsx ../../crates/mirin-metal/target/debug/mirin-metal-host
```

Compare the same controls styled with objects and classes. Append `--dark`
for dark mode. For a new app, start with the [first window guide](../packages/docs/content/docs/first-window.mdx)
and [Metal UI reference](metal/metal-ui.md).

## Troubleshooting

- If the demo cannot locate its host, check the binary path and Cargo
  target directory. A fresh Bun installation only installs JavaScript
  dependencies.
- If a Linux window cannot open, check the graphical session and Vulkan
  device. Development headers alone do not provide a GPU driver.
- If the driver and host disagree about a feature, rebuild the host from
  the same revision and check host stderr. See the
  [protocol and platform notes](metal.md).
