# AGENTS.md - Mirin Metal

Mirin Metal is a Bun-native desktop framework. React runs in Bun and a Rust
host draws native UI with sumi. These instructions apply to the whole
repository unless a deeper entry file overrides them.

`CLAUDE.md` only imports this file. Edit this one.

## Source of truth

- `docs/conventions.md` defines the shared structure, style, safety, testing
  and workflow rules. Read it before editing.
- `docs/architecture.md` covers the running processes, UI thread and transport.
- `docs/api-design.md` records the developer-facing API and design decisions.
  The owner signs off on public API changes.
- `docs/metal.md` covers the tree protocol, host features, platform findings,
  benchmarks and milestones. `docs/metal/engine.md` covers sumi.
- `docs/getting-started.md` covers local setup. `RELEASING.md` covers offline
  source releases.

@docs/conventions.md

## Hard constraints

- Bun is the runtime and package manager. Do not add Node compatibility
  shims to the runtime.
- The Rust host owns the main/UI thread and all UI operations. Send driver
  commands through the existing channels. Keep the stdio protocol typed,
  validate both directions and reserve stdout for protocol messages.
- Preserve the exported Metal packages and the host's protocol negotiation.
  Update code, tests and source-of-truth docs together when behavior changes.
- Follow `forks/README.md` for engine and upstream changes. Preserve licenses,
  notices and upstream provenance.

## Repository layout

- `crates/mirin-metal` is the standalone Rust library and
  `mirin-metal-host` binary, with its own Cargo lockfile, tests and examples.
- `packages/metal` is `@mirinjs/metal`, the React renderer, host
  transport and `mirin-metal run` launcher. It includes demos and benchmarks.
- `packages/metal-host` is `@mirinjs/metal-host`, the prebuilt host for each
  platform. Its version is the crate's.
- `packages/metal-ui` is `@mirinjs/metal-ui`, unstyled UI parts,
  behaviors, theme, Tailwind support, icons and a gallery.
- `forks/sumi` is the engine workspace. The other forks support the host and
  engine. Keep the relevant Cargo patches in sync.
- `packages/docs` is the website. `docs/` holds technical documentation.
- `scripts/` contains source release tooling and its tests.

## Verification

Start with the smallest relevant check. Broaden coverage for shared
contracts, platform behavior or public APIs. From the repository root run

```sh
bun install --frozen-lockfile
bun run fmt-lint
bun run typecheck
bun run test
bun run check:rust
bun run docs:build
git diff --check
```

Use `bun run fmt-lint:fix` for automatic TypeScript fixes and
`bun test packages/metal-ui/test` for just Metal UI.

Run native checks from `crates/mirin-metal`

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --bin mirin-metal-host
```

- Use a real app for UI changes. After building the host, run
  `cd packages/metal && bun demo/counter.tsx` from the repository root.
  Use the host's simulation channel for automated checks.
- For engine changes, build release hosts before and after the change.
  From `packages/metal`, run
  `bun bench/gates.ts <host> --reference=<previous-host>`. See
  `docs/metal.md` section 6 for prerequisites, fork tests and additional gates.
- If a check cannot run, record why and the remaining risk in the handoff.

## Git rules

- Every merge that changes a library's shipped code or public manifest must
  include a version bump for that library. Update exact consumer pins and
  lockfiles together. Bump affected dependents when their shipped pins change.
  Keep prereleases on their prerelease line. After a merge into
  `dashi-X.Y` or `main`, CI publishes unpublished Metal versions to npm
  once checks pass: `main` under `next`, `dashi-X.Y` under its own name. Stable releases need separate approval.

- Branch off the default branch before committing.
- Commit freely at logical checkpoints. Push or open a PR only when asked.
- Never force-push, amend, rebase, squash, reset, or discard shared or user
  changes unless explicitly requested.
- The working tree may be dirty. Preserve unrelated work.
- Do not drop stashes or generated backups unless explicitly asked.
