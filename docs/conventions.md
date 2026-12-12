# Conventions

Shared code-style and structure rules for mirin. `CLAUDE.md` and `AGENTS.md`
are equivalent repository entrypoints. Both reference this rulebook.

## Source Of Truth

- [Architecture](architecture.md) owns the process model, UI thread,
  transport, window lifecycle and distribution boundaries.
- [API design](api-design.md) owns developer-facing contracts. The owner
  signs off on public API changes.
- [Metal](metal.md) owns the element-tree and patch protocols, supported
  platforms, implementation findings, tests and benchmarks.
- [Engine notes](metal/engine.md) describe sumi. [Fork maintenance](../forks/README.md)
  covers upstream changes, provenance and licenses.
- [Getting started](getting-started.md) and [Releasing](../RELEASING.md)
  describe setup and distribution.

Keep these documents synchronized with behavior in the same change.

## Vocabulary

| Term | Meaning |
| --- | --- |
| driver | The Bun application and React reconciler that own state and event handlers. |
| host | The Rust executable that owns the native window, input and rendering. |
| engine | sumi, the GPU UI framework used by the host. |
| transport | Typed commands and events exchanged by the driver and host. |
| public surface | Package exports, the launcher, the Rust crate facade and the documented driver and host protocol. |
| module | A file or folder with a clear surface and private implementation. |
| barrel or facade | An `index.ts` or `mod.rs` that exposes the intentional surface of a module. |

## Project Folder Structure

```txt
crates/mirin-metal/
  src/bin/host.rs   process entry and stdio bridge
  src/lib.rs        Rust library facade
  src/drive.rs      window lifecycle and event loop
  src/render/       native layout and drawing
  examples/         direct Rust examples
  tests/            integration tests and fixtures
packages/
  mirin-metal/      React renderer, transport, launcher, demos and engine gates
  mirin-metal-ui/   unstyled parts, hooks, theme, Tailwind, icons and gallery
  docs/             Mirin Metal website and guides
forks/
  sumi/             engine workspace
  ...               host and engine dependencies
scripts/            source release tooling and tests
docs/               technical documentation and design decisions
```

The host and engine are separate Cargo projects. Keep each lockfile with
its manifest. Run Bun workspace commands from the repository root.

Metal's engine is sumi (`forks/sumi`: Zed's GPUI, forked, renamed and cut to
what Metal calls; every crate stays `Apache-2.0`). It keeps Zed's layout
under `crates/` and is ours to change: a change is an ordinary commit, and a
fix taken from Zed is a row in `forks/sumi/PICKS.md`. The other forks
(`forks/taffy-next`, `forks/wgpu`, `forks/gpu-allocator`, the three AccessKit
crates) still follow their upstreams, each with a `MIRIN.md` that lists
mirin's changes; mark every changed line in a fork, and every place sumi
departs from Zed, with a `// mirin:` comment.

Keep production TypeScript in `src/` and tests, demos, galleries,
generators and benchmarks alongside it. Keep Rust modules named for their
responsibility. Prefer `events.rs`, `window.rs` or `surface.rs` over a
catch-all helper module.

## `lib/` And `shared/`

Use `lib/` for private implementation under the nearest module.

Rules for `lib/`:

- Only the parent module imports from its `lib/`.
- Do not export `lib/` paths through package `exports`.
- Do not import from another module's `lib/`; promote the code to `shared/` or a
  named package module if it is genuinely reused.
- `lib/` may contain internal `types.ts`, `constants.ts`, `values.ts`,
  `parsers.ts`, `platform.ts`, or a further folder when a category grows.
- `lib/` should not contain package entrypoints, CLI entrypoints, side-effectful
  boot code, or public API declarations.

Use `shared/` for reuse by sibling modules inside the same package or example.

Rules for `shared/`:

- Put code in `shared/` only after at least two sibling modules need it or the
  reuse is certain and immediate.
- Keep `shared/` organized by concern: `shared/fs`, `shared/shell`,
  `shared/events`, `shared/validation`, not one catch-all helper file.
- Shared code must still have an owner and tests when it handles paths, URLs,
  archives, shell commands, native events, or manifests.
- Cross-package reuse should graduate to an explicit package export or a small
  dedicated package; do not reach across package `src/shared` folders.

For example, `packages/mirin-metal-ui/src/parts/lib/` holds private
implementation details for the parts. The public option types belong in
`parts/` and are exported through its barrel. Code in the renderer package
uses the declared UI-independent contracts. UI parts import the renderer
through `@mirinjs/metal`.

## TypeScript

- No runtime `any`. Use `unknown` at external boundaries and narrow with a
  parser, schema, or type guard before use.
- Type-level `any` is allowed only when required for inference utilities, such as
  extracting part options from primitive definitions. Add a short comment
  explaining why it is type-only and why `unknown` would lose inference.
- Exported functions, public class methods, and package-surface helpers need
  explicit return types.
- Optional fields must be genuinely optional. Do not use optionality as a
  substitute for incomplete initialization.
- Prefer `??`, `??=`, object spread, `.map`, `.filter`, `.reduce`, `Set`, and
  `Map` over manual sentinel logic and lookup loops.
- Prefer positive predicates (`isReady`, `hasWindow`, `canUpdate`) over negated
  names.
- Use structured parsers for JSON, manifests, config, archive listings, and
  native events. Avoid ad hoc string manipulation when a typed helper is
  reasonable.
- Account for out-of-order async resolution. Correlate events, selections,
  commands and responses by ID, revision or explicit state.

## TypeScript Modules

- `src/` contains production code only.
- Use a package's declared `exports` map across package boundaries. Deep
  imports into another package's source are unsupported.
- Keep one concern per file or folder. For example, keep host transport,
  event parsing and React rendering separate.
- Use `index.ts` or `index.tsx` barrels for folders with a public surface.
  Barrels only re-export symbols. Keep initialization in named modules.
- Keep internal helpers private to the module unless another module genuinely
  needs them.
- Put shared reusable helpers in a named module instead of duplicating logic.
- Avoid exposing internal runtime structures across package boundaries.
  `@internal` members on public classes are wired only from the runtime.
- CLI code should prefer structured command arguments over shell string
  assembly. If shell text is unavoidable, use a dedicated quoting
  helper.

## Rust

- Keep the stdio bridge focused on parsing, dispatch and serialization.
  The library owns window orchestration, state, layout, drawing and input.
- Keep OS-specific handles and unsafe details in the platform module that
  owns them. Use explicit `#[cfg(target_os = "...")]` arms and fallbacks
  where unported targets must still compile.
- Use `pub(crate)` instead of `pub` unless the symbol is intentionally
  public through the crate facade. Prefer private helpers by default.
- `mod.rs` files should mostly declare modules and re-export intentional
  facades. Move substantial implementations into named modules.
- Keep the host's Cargo patches in step with the engine's workspace. Verify
  both the default build and Linux without the `dashi` feature when
  changing a platform dependency.

## Rust Safety

- Keep `unsafe` blocks as small as practical and place them in the lowest-level
  platform module that can own the invariant.
- Every `unsafe` block needs a nearby `SAFETY:` comment naming the invariant it
  relies on.
- Wrap unsafe/native calls in small safe functions before exposing them to
  the renderer.
- No panics across FFI. FFI functions return neutral values, null pointers, or
  error codes.
- `expect()` is allowed only for impossible invariants and must describe the
  invariant. Prefer graceful fallback for user-, config-, OS-, or IO-controlled
  failures.
- Never expose raw registries, mutexes, or platform handles across module
  boundaries unless that module is explicitly a facade for the handle.
- Handle close and lifecycle re-entrancy carefully. Release registry locks
  before calling a platform path that can re-enter Rust.

## State And Threading

- Run native UI operations on the host's main thread. Reader and writer
  threads use channels. They must never operate on UI handles directly.
- Keep thread-local registries in the module that owns the resource.
  Keep lock lifetimes short.
- Serialize driver commands and events as explicit JSON envelopes and
  validate both directions. Keep stdout reserved for protocol messages.
- Preserve feature negotiation and older host fallbacks. Keep the native
  announcement, TypeScript parser, public types and tests in sync. A failed
  patch must allow recovery from a complete tree.

## Security Boundaries

Treat these as untrusted:

- app config paths and names
- release metadata and archive names
- downloaded archives
- URLs and redirects
- environment variable overrides
- generated shell scripts
- native events, trees, patches and embed messages
- data read from the filesystem, network, or subprocess stdout/stderr

Rules:

- Validate before joining paths, copying files, writing launchers, or extracting
  archives.
- Reject archive traversal before extraction.
- Keep release artifact names flat and validate hashes before use.
- Use HTTPS for network downloads, except loopback HTTP for local testing.
- Prefer structured command arguments over shell strings.
- If shell text is unavoidable, quote with a dedicated helper and test the edge
  cases.
- Never add a permissive parser at a trust boundary just to make a happy path
  shorter.
- Do not log secrets, tokens, or full local paths unless the output is
  explicitly diagnostic and user-controlled.
- Pin GitHub Actions to immutable full commit SHAs. Keep the major release in an
  inline comment so automated updates and review remain readable.

## File Size And Splitting

Target normal source files at 300 lines or less.

When a file exceeds that:

- split by concern before adding more behavior
- name the extracted module by responsibility, not by data structure
- preserve public imports through an `index.ts` or `mod.rs` facade while moving
  internals
- move tests and docs with the behavior
- document intentional exceptions only for generated code, compact protocol
  tables, or tightly coupled native glue

Line count is a smell, not a machine rule. A 320-line cohesive protocol parser is
better than five arbitrary 60-line fragments; a 600-line mixed boot/handler/task
module should be split.

## Tests

- Pure helpers need unit tests when touched: path normalization, URL validation,
  archive layout checks, manifest parsing, event decoding, package metadata
  validation, and config normalization.
- Native/UI behavior should be verified with real app smokes or example builds
  instead of fake isolated tests.
- Bug fixes should add the smallest test that would have caught the bug when
  practical.
- Keep tests close to the module they exercise unless they cover a full package
  workflow.
- If a behavior is difficult to automate, record the manual reproduction and
  verification steps in the relevant doc or handoff.

## Verification

Run the relevant subset before handoff. From the repository root use

```sh
git diff --check
bun install --frozen-lockfile
bun run fmt-lint
bun run typecheck
bun run test
bun run check:rust
bun run docs:build
bun audit
```

Run host checks from `crates/mirin-metal`

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --bin mirin-metal-host
cargo test --locked
cargo audit
cargo deny --all-features check --warn advisory-ignored advisories
```

The dependency security job runs `cargo deny` on the host with all
features. [The host policy](../crates/mirin-metal/deny.toml) lists six
maintenance notices without a fixed release. Each stays visible as a
warning. Remove its entry when the dependency is replaced or the notice
is withdrawn. New advisories still fail the check.

Use the [setup notes](getting-started.md) for platform prerequisites.
On Linux also run Clippy and tests with `--no-default-features`. The Linux
engine tests need `dbus-daemon` for the power profile integration test and
a Vulkan driver for the atlas tests. CI uses Mesa's software Vulkan.

Run the engine's own checks from `forks/sumi`

```sh
cargo fmt --all --check
cargo test --locked --workspace --lib --tests
cargo audit
```

Use [Metal section 6](metal.md) for fork tests and engine gates. For an
engine change, build both release hosts and run
`bun bench/gates.ts <host> --reference=<previous-host>` from
`packages/mirin-metal`.

After building the debug host, use a real app for native behavior. From
the repository root run one of the following commands.

```sh
(cd packages/mirin-metal && bun demo/counter.tsx)
(cd packages/mirin-metal-ui && bun bench/parts-check.tsx ../../crates/mirin-metal/target/debug/mirin-metal-host)
```

Use the simulation channel for automated input. If a check cannot run,
state why and identify the remaining risk.

## Workflow

- Prefer the smallest safe change that solves the problem.
- Follow existing patterns before introducing new abstractions.
- Fix root causes instead of layering on workarounds.
- Do not add dependencies unless the current stack cannot solve the problem
  cleanly.
- Keep changes scoped. Avoid drive-by refactors outside the feature or cleanup
  pass being worked.
- Update supporting artifacts when required: docs, examples, generated files,
  package metadata, release notes, or platform milestone notes.
- Use `tasks/todo.md` for non-trivial cleanup work that needs a visible
  checklist, acceptance criteria, and checkpoint notes.
- Use `tasks/lessons.md` for failure modes and prevention rules after repeated
  corrections.
- Do not create task files for one-line fixes.
- Commit freely at logical checkpoints, using a clear conventional subject.
  Push or open a PR only when asked; never commit directly to main in
  multi-branch repos — branch first. Suggested types:
  `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `chore`, `build`,
  `ci`, `security`.
