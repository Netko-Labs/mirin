# mirin-metal

This crate provides the Rust library and `mirin-metal-host` executable for
[Mirin Metal](../../README.md). The host reads newline-delimited JSON from
Bun, applies trees, patches and commands on the UI thread, and reports
events on stdout. [sumi](../../forks/sumi) owns native rendering.

## Build and test

Follow [Getting started](../../docs/getting-started.md) for system
dependencies. Run these commands from this directory.

```sh
cargo build --locked --bin mirin-metal-host
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Use `--release` for benchmarks. On Linux, `--no-default-features` builds
without the Dashi compositor extensions. The crate keeps its own lockfile
and builds the engine and [forks](../../forks/README.md) by path.

## Run the examples

```sh
cargo run --locked --example hello
cargo run --locked --example counter
```

The Rust examples use channels to drive the library directly. To run the
React counter with the debug host, install Bun dependencies at the repository
root, then run from this directory

```sh
cd ../../packages/mirin-metal
bun demo/counter.tsx
```

See [Architecture](../../docs/architecture.md) for thread ownership and
lifecycle, [Metal](../../docs/metal.md) for the protocol and verification
gates, and [Releasing](../../RELEASING.md) for the offline source archive.
