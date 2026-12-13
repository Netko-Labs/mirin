<div align="center">

<img src="packages/docs/public/kome.svg" alt="Kome, the Mirin mascot" width="88" height="88">

# Mirin Metal

**Build native desktop apps with React and Bun.**

[Docs](https://mirin.netko.dev) · [Examples](#examples) · [llms.txt](https://mirin.netko.dev/llms.txt)

</div>

Write your UI with JSX, hooks, and flexbox or grid layouts. React runs in
Bun. A Rust host draws each window on the GPU with [sumi](forks/sumi),
Mirin's engine derived from Zed's GPUI. Presses, edits and other input travel
back to your React handlers.

**Alpha.** Linux is the primary target, with Wayland and X11 support. CI
also builds and tests the native crate on Apple Silicon. The Windows job
checks document editing, UI Automation, app launches and driver updates. See [platform support](packages/docs/content/docs/platform-support.mdx).

This checkout now contains only Mirin Metal. The deprecated browser runtime
and its app tooling are available in Git history. Existing apps need a Metal
UI and driver entry point to run here.

## Run the counter

Install [the build dependencies](docs/getting-started.md) first. From this
checkout run

```sh
bun install --frozen-lockfile
cargo build --locked --manifest-path crates/mirin-metal/Cargo.toml --bin mirin-metal-host
cd packages/mirin-metal
bun demo/counter.tsx
```

Press **tap me** to increment the count. Edit the component and restart Bun
to see changes. Rebuild the host when you change Rust.

## Examples

- [Counter](packages/mirin-metal/demo/counter.tsx) mounts a stateful React
  component with `render` and `spawnNativeHost`.
- [Metal UI gallery](packages/mirin-metal-ui/gallery/main.tsx) shows controls
  styled with objects and Tailwind classes.
- [Rust examples](crates/mirin-metal/examples) show how to drive the
  renderer directly.

## Repository guide

| Component | What it does |
| --- | --- |
| [@mirinjs/metal](packages/mirin-metal) | React renderer, primitives, window hooks, native transport and `mirin-metal run` |
| [@mirinjs/metal-ui](packages/mirin-metal-ui) | Unstyled parts, behavior hooks, theme, Tailwind classes and icons |
| [mirin-metal-host](crates/mirin-metal) | Window lifecycle, rendering, native input and accessibility |
| [sumi and dependencies](forks) | GPU drawing, layout, text and platform integration |
| [Docs site](packages/docs) | Guides, examples, search and Markdown exports |

Read the [architecture](docs/architecture.md), [API design](docs/api-design.md)
and [Metal specification](docs/metal.md) for implementation details. See
[Contributing](CONTRIBUTING.md) for local checks and [Releasing](RELEASING.md)
for offline source builds.

## License

Mirin is [MIT licensed](LICENSE). The [engine and forks](forks/README.md)
retain their own licenses and notices.
