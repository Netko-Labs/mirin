# Mirin Metal cleanup

## Acceptance checks

- [x] Pull the default branch and start a separate branch from a clean checkout.
- [x] Confirm which crates, packages, forks, examples and guides Metal uses.
- [x] Remove the retired runtime, platform packages, scaffold, examples and tooling.
- [x] Keep the Metal host, driver, UI, website, offline source release and engine checks working.
- [x] Review the retained code against the conventions and sync both agent guides.
- [x] Verify the lockfiles, builds, tests, documentation links and remaining references.

## Checkpoints

- Started from `929547d2`. The Metal host already has its own manifest and
  lockfile. Keep its output under `crates/mirin-metal/target` for the demos
  and driver. Keep the independent engine workspace in `forks/sumi`.
- The public docs site already teaches Metal. The old project generator
  also carried a Metal UI guide, which belongs in the Metal documentation.
- The renderer now preserves the host's `keepsFocus` flag. Parser tests
  cover malformed numeric values and events with the wrong root ID.
- Accessibility and focus modules expose their APIs through small Rust
  facades. All seven unsafe blocks in the host crate have safety comments.
- The two native lockfiles now use compatible dependency updates. Both
  Cargo audits pass with six maintenance warnings each.
- The Linux power profile test starts a private D-Bus daemon. CI now
  installs it alongside Mesa's software Vulkan driver.

## Verification

- Frozen installs, strict lint, type checking, Bun audit and all 281 Bun
  tests passed. The docs build generated 22 pages. All 105 local links
  and the retained package entry points resolved. The retired runtime
  has no remaining build, workspace or release references.
- Rust formatting and Clippy passed, including Linux Clippy with and
  without the default features.
- On macOS, 468 host tests and 13 native UI interactions passed. This
  machine lacks Xcode's offline Metal compiler, so the checks used Rust
  1.99 and `sumi-platform/runtime_shaders`. The UI run exposed a React
  development warning on keyed elements. A regression test covers the fix.
- On Linux ARM64, 485 host tests passed with default features and again
  without them. The sumi workspace passed 659 tests. The release archive
  passed checksum verification and built an optimized host offline with
  an empty Cargo cache.

## Remaining findings

- Excluding generated icons, 37 Rust and eight TypeScript files in the
  host, driver and UI source trees exceed the 300-line guideline. Some
  contain inline tests or protocol tables. Review the event loop in
  `drive.rs` and the stdio bridge in `bin/host.rs` before extending them.
- The Cargo audits flag the same six unmaintained dependencies in both
  projects. Vite also warns about a large JavaScript chunk in the docs.
