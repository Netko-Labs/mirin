# Contributing to Mirin Metal

Start with [Getting started](docs/getting-started.md) to install Bun and
Rust, build the host and open a demo. Read [the conventions](docs/conventions.md)
before editing. Branch from `main` and preserve unrelated work.

The React driver lives in [packages/metal](packages/metal).
[Metal UI](packages/metal-ui) builds on its public exports.
The [Rust host](crates/mirin-metal) and [sumi](forks/sumi) have independent
Cargo manifests and lockfiles. Follow the [fork instructions](forks/README.md)
when changing engine code or an upstream dependency.

## Check your change

Run a focused test first. From the repository root, the shared checks are

```sh
bun install --frozen-lockfile
bun run fmt-lint
bun run typecheck
bun run test
git diff --check
```

Run `bun run docs:build` for the [website](packages/docs/README.md).
For native changes, run the following from `crates/mirin-metal`

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --bin mirin-metal-host
```

Check native behavior in a real app, using the host's simulation channel
for automated input. For engine changes, compare the previous and new
release hosts using the [Metal gates](docs/metal.md). Record any missing
checks and remaining platform risks.

Update the [architecture](docs/architecture.md), [API design](docs/api-design.md),
[Metal specification](docs/metal.md) or [release guide](RELEASING.md) alongside
changes they describe. The owner signs off on public API changes.
Agent instructions live in `AGENTS.md`, which `CLAUDE.md` imports.

Commit on a topic branch. Leave shared history intact. Push, open a pull
request or publish a release only when asked.
