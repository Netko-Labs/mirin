# Mirin API Design

Status: **v1 agreed with project owner (2026-06-09).** Remaining open items in §6.

Design stance: an app is *described*, not wired up. A pure-data manifest is the app's skeleton — windows, identity, engine settings — and a free-form main module holds runtime behavior. Imperative APIs are escape hatches off live handles, not the primary model.

## 1. Manifest + main split

A mirin project has two entry points:

**`mirin.config.ts`** — a pure-data manifest. No functions, no side effects; statically analyzable so `mirin build`/`mirin dev` can read it without executing app code.

```ts
// mirin.config.ts
import { defineConfig } from "mirinjs/config";

export default defineConfig({
  // `id`: letters, digits, ".", "_", "-". `name`: one folder name (no path
  // separator), and not one the build keeps for itself (`release`, `dev`,
  // `workers`, `sidecars`, `host`). The CLI refuses anything else: both name
  // folders that `build` and `dev` delete and recreate.
  id: "dev.peje.hello",
  name: "Hello",
  // Production bundles keep only these CEF locale packs. Omit `cef` to ship all.
  cef: { locales: ["en-US"] },

  windows: {
    main: {
      title: "Hello, mirin",
      width: 1024,
      height: 768,
      url: "app://ui/index.html",   // bundled assets; http(s):// also allowed
      show: "ready",                // don't flash white: show on first paint
    },
    // windows with `open: "manual"` are templates, instantiated later
    // via app.windows.open("name")
  },
});
```

**`src/main.ts`** — the runtime module, run in the Bun Worker after the manifest is loaded:

```ts
// src/main.ts
import { app } from "mirinjs";
import { router } from "./rpc";

app.serve(router);

app.on("ready", async () => {
  console.log("all auto-open windows are up");
});

app.on("window-all-closed", () => {
  app.quit();                       // default behavior; shown for clarity
});
```

Declared windows with no `open` field open automatically at launch, before `ready` fires. `defineConfig` is an identity function that exists for typing/intellisense; the manifest must remain serializable data.

`cef.locales` is an optional production-package allowlist using BCP 47 tags.
Keeping only the languages an app ships can remove tens of megabytes from CEF
and every updater, installer, and Linux package derived from it. Development
bundles retain the complete downloaded runtime.

`app://` is mirin's bundled-asset scheme, served from the app bundle through a CEF scheme handler (dev mode points it at the working tree).

## 1a. Metal engine config (accepted 2026-10-29)

A project picks its UI engine in the manifest. Metal apps declare window UI as
a component module instead of a URL; the rest of the manifest keeps its meaning.
Design and rationale: `docs/metal/spec.html` §10–11.

```ts
export default defineConfig({
  id: "dev.netko.anko",
  engine: "metal",                    // "cef" (default) | "metal"
  capabilities: [],                   // privileged surfaces/APIs, e.g. "shell.surface", "session.lock"
  windows: {
    main: { title: "Anko", width: 1280, height: 820, view: "src/windows/main.tsx", titleBar: "unified" },
    panel: {
      view: "src/windows/panel.tsx",
      // Wayland layer-shell surface for desktop-shell UI (panels, docks, launchers).
      surface: { layer: "top", anchor: ["top", "left", "right"], exclusiveZone: 36, keyboard: "on-demand" },
    },
  },
});
```

- `engine` selects the flavor at build time; Metal packages `libmirin_metal`
  and no CEF.
- `windows.*.view` (Metal) and `windows.*.url` (CEF) are mutually exclusive by
  engine; using the other one is a config error naming the right key.
- `windows.*.surface` is Metal-only; CEF rejects it with a clear error. Its
  `role` is `layer` (default), `popup`, or `lock`; `output` names the screen
  a layer surface shows on (an output name such as `eDP-1`; the alpha host
  takes one name, and a surface on every screen is one host per screen; the
  manifest's `output: "all"` will do that for an app). Layer surfaces also take `margin` (px, or per edge) and
  `namespace` (the surface's purpose for the compositor; defaults to the
  title). `opaque: true` (a layer or a lock surface) says the app paints
  every pixel of the surface with no alpha: it is opened opaque, as a window
  is, so its text can be subpixel and the compositor need not blend it;
  what is left unpainted is black. Default false: transparent where the
  tree is, text in grays (docs/metal.md §4). The alpha host already opens layer surfaces through
  `spawnNativeHost(binary, { surface })` (docs/metal.md §6). A `lock` surface
  locks the session (ext-session-lock-v1) on the screen its `output` names
  (the first the compositor advertised when unset or unknown) and takes no
  other options but `opaque` and `output`; a lock screen on every screen is
  one host per screen. It unlocks only when the driver calls `unlock()` on the host
  transport (the host line `{"unlock": true}`). If the host exits or is killed
  first, the session stays locked, so a crashing lock screen never unlocks.
- `windows.*.titleBar` is Metal-only: `"standard"` (default) or `"unified"`. A
  unified window puts the app's own toolbar in the title bar, as macOS Notes
  does: the content runs to the top edge and the compositor's window controls
  are drawn over it. Only Dashi's compositor does this (through its private
  `dashi-chrome-v1` protocol, docs/metal.md §4); elsewhere it falls back to
  the standard title bar. The alpha host takes it as
  `spawnNativeHost(binary, { titleBar })` (`MIRIN_METAL_TITLEBAR`, strictly
  `standard` or `unified`). `@mirinjs/metal` adds `useWindowChrome()`, which
  returns `{ titleBar, controls }` (`titleBar` is the style the window
  effectively has; `controls` is the `{ x, y, width, height }` the window
  controls cover, to leave empty, or `null` for none), and a `dragRegion`
  boolean on `<View>`: a press moves the window, a double click zooms it, and
  children with their own press handlers or inputs keep their clicks.
  `useHideWindowControls(hidden)` hides those controls while any mounted
  component says so (a sidebar that holds them in its top row, hidden):
  none drawn and presses there are the app's; `controls` still reports their
  area. Where the compositor or host can't, they stay.
  `useWindowControlsOrigin({ x, y } | null)` places them (the top-left of
  their area, window pixels) while mounted: a sidebar on the right, or
  floating in, with the controls in its first row. `useWindowChrome().movable`
  says whether they go where asked (Dashi's dashi-chrome-v1 v6); where it is
  false they stay put and `controls` says where.
- `capabilities` lists privileged surfaces and APIs. The session grants them per
  app id; an app using a privileged key it was not granted fails at startup.
- `cef.*` is ignored on Metal with a warning.
- Status: accepted, not yet implemented (milestones R2 and R7).

## 1a2. Metal element: `<Embed>` (proposed 2026-12-08, for the owner's sign-off)

`@mirinjs/metal` exports `Embed` and `EmbedProps`: a box showing what
another process draws (Dashi's browser shows its pages this way). Props:
`socket` (the producer's absolute socket path) and `style` (`width`,
`height`, `flex`, `borderRadius`, `opacity`, as `<Image>`'s). Input goes
from the host straight to the producer, so it takes no event handlers.
The host side and its protocol are `docs/metal.md`, "Embedded surfaces
(Linux)"; `protocol.embed` says whether the host draws it.

```tsx
<Embed socket="/run/user/1000/page.sock" style={{ flex: 1, borderRadius: 10 }} />
```

- Status: implemented; the owner signs off on it as public API.

## 1b. Metal UI: `@mirinjs/metal-ui` (accepted 2026-12-03)

`@mirinjs/metal-ui` is behaviors without a look, on UI SDK's model
(vercel-labs/ui, Apache-2.0: its design, none of its code, which needs a DOM).
It replaced the shadcn/ui port. A primitive is options, state, an api, and
named parts; each part maps state to Metal view props (focus, handlers,
accessibility) and to `data-*` attributes. Nothing in it paints: apps, kits
(Dashi's) and agents build looks on it.

```tsx
import { LayerHost, Menu, ThemeProvider, useTheme } from "@mirinjs/metal-ui";
import { TailwindStyles } from "@mirinjs/metal-ui/tailwind";

<Menu.Root>
  <Menu.Trigger style={({ pressed }) => ({ opacity: pressed ? 0.8 : 1 })}><Text>File</Text></Menu.Trigger>
  <Menu.Content className="p-1 rounded-md bg-popover">
    <Menu.Item value="open" onSelect={open} className="h-7 px-2 data-[highlighted]:bg-accent"><Text>Open…</Text></Menu.Item>
  </Menu.Content>
</Menu.Root>
```

- **Every part** takes `style` and `className`, each a value or a function of
  the part's state (`checked`, `open`, `pressed`, `hovered`, `focusVisible`,
  …); `children` as a node or a function of state; `render` to replace its view
  and keep the behavior; and any Metal view prop. Order: the behavior's style,
  then `className`, then `style`. App handlers run before the behavior's and may
  `preventDefault()` it; the props a behavior needs (`focusable`, `focusGroup`,
  `focusTrap`, `occlude`, `onWindowKeyDown`) are its own.
- **Change callbacks** are `on<Value>Change(value, { reason, event? })`,
  controlled when the app passes the value.
- **State names** match UI SDK's and Radix's: `data-state`, `data-disabled`,
  `data-highlighted`, `data-selected`, `data-pressed`, `data-focused`,
  `data-invalid`, `data-side`, `data-align`, `data-orientation`, `data-slot`.
- **Tokens**: one schema (`color`, `radius`, `space`, `font`, `control`,
  `mode`), read by `useTheme()` and by the Tailwind translator; one neutral
  default pair, no presets.
- **Tailwind is opt in**: `<TailwindStyles>` registers the translator as the
  parts' class resolver; without it `className` warns once in development.
- **Composing**: `@mirinjs/metal-ui/behaviors` (hooks that return props for a
  plain `View`) and `@mirinjs/metal-ui/kernel` (`definePrimitive(...).parts(...)`,
  `createParts`, `createHook`).
- Parts in 0.2: Button, Toggle, Switch, Checkbox, RadioGroup, Slider, Tabs,
  Collapsible, Select, Listbox, Combobox, Menu, ContextMenu, Popover, Tooltip,
  Dialog, Field, Form, Input, Textarea, Toast.

## 2. Imperative escape hatches

Everything declared is reachable as a live, typed handle at runtime:

```ts
const main = app.windows.get("main");        // typed: known window names
await main.setTitle("Hello again");
main.on("moved", ({ x, y }) => { ... });     // typed events
for await (const _ of main.events("focus")) { ... }  // or async iteration

// fully dynamic window — same options shape as the manifest
const scratch = await app.windows.open({
  name: "scratch",                            // optional; omitted → "window-<id>"
  title: "Scratch", width: 400, height: 300, url: "app://ui/scratch.html",
});
await scratch.close();
```

Principles:
- Every imperative API takes the *same options object* as its declarative twin. Nothing is config-only or runtime-only.
- All mutating calls are `async` (they cross the FFI/main-thread boundary); reads of declared facts (`main.name`) are sync.
- Events come as `.on(type, fn)` **and** `.events(type)` async iterators, both fully typed.
- Dynamic windows are handle-first; `name` is an optional registration for later lookup. *(Defaulted decision — veto if you want handle-only.)* Passing no name does not leave the window nameless: `handle.name` is always a string, falling back to `window-<id>`, so `windows.get()` and the devtools `/state` can address every window.

## 2a. Transparent windows & native materials (macOS)

A window can be genuinely see-through and sit on a native macOS material — Apple's **Liquid Glass** or classic **vibrancy** — rendered *behind* the web UI:

```ts
windows: {
  panel: {
    url: "app://ui/index.html",
    titleBarStyle: "hidden",
    material: { type: "liquidGlass", cornerRadius: 18, tint: "#3b82f6aa" },
    // material implies a transparent window; the page uses a clear/translucent
    // background so the native material shows through.
  },
}
```

- `material` is either a name (`"liquidGlass"`, `"sidebar"`, `"hud"`, `"popover"`, `"menu"`, `"underWindowBackground"`, `"fullScreenUI"`, …) or `{ type, tint?, cornerRadius? }`. `tint` (Liquid Glass only) is a CSS hex color.
- `material` implies `transparent: true`. Transparent windows render **windowless (OSR)** — a windowed CEF browser can't be see-through — so the page should draw no opaque background.
- `"liquidGlass"` needs macOS 26+ (`NSGlassEffectView`); on older systems it falls back to a frosted vibrancy material automatically.
- Swap it live: `await win.setMaterial("popover")` / `await win.setMaterial({ type: "liquidGlass", tint: "#ec4899aa" })` / `await win.setMaterial(null)` to remove it.
- `transparent: true` with no `material` gives a plain see-through window with rounded corners.

See `examples/spotlight` (Liquid Glass command palette) and `examples/liquid-glass` (live material picker).

**Dock icon (macOS).** A resident, hotkey-summoned app can drop out of the Dock and menu bar entirely:

```ts
app.dock.hide();   // accessory app: no Dock tile, no menu bar (windows still show)
app.dock.show();   // back to a regular app
```

Calls made before the app is ready are applied once it is. Combine with `titleBarStyle: "hidden"` for a chromeless, Dock-less panel (the Spotlight example does both).

## 3. Typed RPC

One router definition; both sides infer from it. No channel strings, no `any`. The router is **global** — any webview can call any procedure — and every handler receives a `ctx` identifying the caller. Per-window scoping can layer on post-MVP.

```ts
// src/rpc.ts — imported by BOTH main process and UI code
import { rpc } from "mirinjs/rpc";

export const router = rpc.router({
  // request/response (UI → main)
  getUser: rpc.query(async (id: string, ctx) => {
    ctx.window;                     // WindowHandle of the caller
    ctx.webview;                    // webview id
    return db.users.find(id);
  }),
  saveNote: rpc.mutation(async (note: { title: string; body: string }) => { ... }),

  // main → UI push
  progress: rpc.event<{ pct: number }>(),
});

export type Router = typeof router;
```

`query` and `mutation` share runtime behavior in the MVP; the distinction is semantic and reserves room for caching/invalidation later.

In the webview (any frontend stack — plain browser JS over `window.mirin`):

```ts
// ui/api.ts
import { client } from "mirinjs/client";
import type { Router } from "../src/rpc";

export const api = client<Router>();

const user = await api.getUser("42");          // typed: User
api.progress.on(({ pct }) => render(pct));     // typed push events
```

In the main process, pushing to a specific webview or broadcasting:

```ts
app.windows.get("main").rpc.progress.emit({ pct: 80 });
app.rpc.progress.broadcast({ pct: 80 });
```

Implementation notes (see architecture.md §4): JSON frames over a token-authenticated localhost WebSocket; handlers run in the Bun Worker.

### Nested routers

A router's routes can be other routers, to any depth, so an app can keep its controllers apart and still serve one router (`app.serve` takes one router; a second call replaces the first):

```ts
const windowController = rpc.router({
  min: rpc.mutation((_: null) => { /* … */ }),
  close: rpc.mutation((_: null) => { /* … */ }),
  focused: rpc.event<{ id: number }>(),
});

export const router = rpc.router({
  window: windowController,
  install: rpc.router({ getVersionList: rpc.query((_: null) => versions()) }),
});

await api.window.min(null);
await api.install.getVersionList(null);
api.window.focused.on(({ id }) => highlight(id));
app.rpc.window.focused.broadcast({ id: 1 });
```

- On the wire a nested procedure is named by its path, joined with dots (`window.min`); flat routers keep their names, so existing apps are unchanged.
- `rpc.router` throws when two procedures end up with the same path (a flat `"window.min"` beside a nested `window.min`), when a value is neither a procedure nor a router, and when a router contains itself.
- Inside a nested router the names `on`, `then`, `emit`, `broadcast`, `apply`, `bind`, `call`, and `toString` are taken: the client and the emitters are proxies that only know the router's type, and use those names for subscribing, for staying a normal function, and for sending. Top-level names are not restricted.
- Calling a path that isn't a query or mutation fails with a message that says what it is: unknown, an event, or a router (with some of its procedures).

Requested in Netko-Labs/mirin#21; accepted by the owner 2026-11-01.

## 4. Shipped feature families

The original MVP left native shell APIs out. They now exist as focused modules
off the main-process API:

- `menu.setApplicationMenu(template)` / `menu.popup(template)` for app and context menus.
- `new Tray({ title, tooltip, menu, onClick })`.
- `notification.show({ title, body? })` for a best-effort native desktop notice.
- `dialog.openFile()` / `dialog.saveFile()` / `dialog.message()`.
- `clipboard.readText()` / `clipboard.writeText(text)`.
- `globalShortcut.register(accelerator, fn)`.
- `WindowHandle` controls: minimize, maximize, restore, fullscreen, focus, show,
  hide, center, always-on-top, position, material changes.
- macOS `app.dock.hide()` / `app.dock.show()`.
- `app.sidecar(name, opts)`, `resolveSidecar(name)`, and `resolveWorker(name)` for bundled sidecars and
  extra workers declared in `mirin.config.ts`; config names are safe filename
  segments and source paths are project-relative.
- `resolveResource(name)` for directories declared under `resources` in
  `mirin.config.ts`, copied verbatim into the bundle (a packaged server, data
  files). Under `mirin dev` it resolves to the source directory. Mach-O files inside are
  codesigned with the bundle when a Developer ID is set.
- `app.updater` for packaged apps built with `release.baseUrl`. A release
  pipeline overrides `release.channel` / `release.baseUrl` per build with
  `MIRIN_RELEASE_CHANNEL` / `MIRIN_RELEASE_BASE_URL` (and the version with
  `MIRIN_APP_VERSION`). `checkForUpdate()`
  reports the channel manifest only when its version is newer than the running
  one (loose semver: numeric segments, prerelease below release); an older or
  equal manifest, as after a rollback, is not offered.
- `devtools.event({ type, msg?, data? })` to publish a domain event into the
  development event stream, and `devtools.expose(name, () => state)` to publish live
  app state at the inspector's `/state`. Both are inert in a packaged build.
  See `docs/agent-devtools.md`.

Still future: multi-webview-per-window (BrowserView equivalent), user preload
scripts, session/cookie controls, payload encryption or a CEF IPC replacement for
the localhost RPC data plane, and a Windows WebView2 backend option.

## 5. Package layout (developer's view)

| Import | Runs in | Contents |
|---|---|---|
| `mirinjs` | Bun main process | `app` singleton, window handles, lifecycle, shell APIs |
| `mirinjs/config` | manifest (build-time) | `defineConfig` + manifest types |
| `mirinjs/rpc` | shared (types + handlers) | `rpc.router/query/mutation/event` |
| `mirinjs/client` | webview (browser) | `client<Router>()`, `window.mirin` typings, `windowControls` |
| `mirinjs/devtools/session` | any process (no FFI) | the `.mirin/dev/` session protocol: paths, readers, writers, record types |
| `mirinjs/check` | dev machine (CLI process) | `defineCheck` + the `CheckDriver` contract a `mirin check --scenario` file is written against |
| `@mirinjs/cli` (`mirin`) | dev machine | `init`, `dev`, `check`, `doctor`, `build`, `release` |
| `@mirinjs/metal` | Metal driver (Bun) | the React renderer: `View`, `Text`, `TextInput`, `render`, `spawnNativeHost` |
| `@mirinjs/metal-ui` | Metal driver (Bun) | unstyled parts, `LayerHost`, `ThemeProvider`, `useTheme` (§1b) |
| `@mirinjs/metal-ui/behaviors` | Metal driver (Bun) | behavior hooks for plain views |
| `@mirinjs/metal-ui/kernel` | Metal driver (Bun) | `definePrimitive`, `createParts`, `createHook` |
| `@mirinjs/metal-ui/tailwind` | Metal driver (Bun) | `TailwindStyles`, `tw()` |
| `@mirinjs/metal-ui/icons` | Metal driver (Bun) | lucide icons |

`mirinjs/check` is types plus one identity function: the scenario runs inside the
CLI, which owns the inspector connection, but the contract ships with the runtime so
an app can write a scenario without importing CLI internals. Same split as
`mirinjs/devtools/session`. See docs/agent-devtools.md for the driver surface.

## 6. Resolved & open items

Resolved 2026-06-09 with owner: split manifest+main (over single `defineApp` file); `query`/`mutation`/`event` naming (over flattened `fn`); `app://` scheme; global router + ctx (over per-window routers).

Resolved 2026-11-01 with owner: nested routers, named on the wire by dotted paths (§3, Netko-Labs/mirin#21).

Resolved 2026-12-03 with owner: `@mirinjs/metal-ui` becomes unstyled behaviors on UI SDK's model, with no shadcn port kept (§1b); parts take style objects and Tailwind classes; icons stay in the package; parts ship no default look; the undo stack lives in `/behaviors`.

Still open (low stakes, decide when implementing):
1. `ctx` shape details (abort signal? headers-like metadata?).
2. Whether `app.on("ready")` listeners registered after ready fire immediately (lean: yes, promise-like semantics).
