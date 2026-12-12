# Mirin Metal cleanup

## Acceptance checks

- [x] Pull the default branch and start a separate branch from a clean checkout.
- [x] Confirm which crates, packages, forks, examples and guides Metal uses.
- [x] Remove the retired runtime, platform packages, scaffold, examples and tooling.
- [ ] Keep the Metal host, driver, UI, website, offline source release and engine checks working.
- [x] Review the retained code against the conventions and sync both agent guides.
- [ ] Verify the lockfiles, builds, tests, documentation links and remaining references.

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
