# Releasing Mirin Metal

A `v*` tag publishes a GitHub release with the source for
`mirin-metal-host` and a SHA-256 checksum. The archive contains the Rust
crate, its local forks, the license, build instructions, and vendored
dependencies for offline builds. The TypeScript packages have their own
versions and stay out of the release archive.

## Prepare the version

Choose an unused version. Earlier releases already occupy some
`v0.1.0-alpha.*` tags. Update `version` in
`packages/metal/package.json` and refresh its workspace entry in
`bun.lock`. Check the diff, run the checks in
[the conventions](docs/conventions.md), and merge the changes into `main`.
The renderer version determines the release tag and archive name.

From the merged commit on an up-to-date `main`, run

```sh
version=$(bun scripts/metal-source.ts version)
git tag -a "v$version" -m "Mirin Metal v$version"
git push origin "v$version"
```

[The release workflow](.github/workflows/release.yml) checks the tag and
its ancestry, validates the source, builds the host from the archive
offline, then uploads the archive and checksum to a draft. It publishes
only after both files upload. Versions with a prerelease suffix are marked
as prereleases on GitHub.

## Metal libraries

`@mirinjs/metal` and `@mirinjs/metal-ui` have independent versions outside
the platform release. Bump every changed library in its merge and update
Metal UI's exact Metal dependency when Metal changes. Run `bun install`,
`bun scripts/check-library-versions.ts BASE`, typecheck and tests.
Update the corresponding Dashi pins and lockfile together.

After a merge into `dashi-X.Y` or `main`, CI publishes every alpha version
npm lacks once all checks pass, including one an earlier failed run missed.
`main` publishes under `next` and `dashi-X.Y` under a tag of its own name,
because their APIs differ. The branches share version numbers, so take the
next number npm has free. It packs and verifies every candidate
before using the repository's `NPM_TOKEN` to publish Metal, then Metal UI.

## Prebuilt hosts

`@mirinjs/metal-host` carries `mirin-metal-host` for macOS, Linux and Windows,
one optional dependency per platform. Its version is the crate's: bump
`version` in `crates/mirin-metal/Cargo.toml` and let Cargo refresh the lockfile.
CI asks for the bump whenever the crate, the package or a shipped part of
`forks` changes. Every manifest is generated from that version.

CI builds, installs and starts each host whenever npm lacks the version, also
on a pull request. `main` then publishes the platforms first and
`@mirinjs/metal-host` last, under `next`. Rust builds are not reproducible, so
CI skips a published version instead of comparing it. The source release stays
separate.

To try one locally, run

```sh
cargo build --locked --profile dist --manifest-path crates/mirin-metal/Cargo.toml --bin mirin-metal-host
bun scripts/host-packages.ts platform darwin-arm64 crates/mirin-metal/target/dist/mirin-metal-host hosts
bun scripts/host-packages.ts main hosts
bun scripts/check-host-package.ts darwin-arm64 hosts
```

To preview without publishing, run
`bun scripts/prepare-library-release.ts BRANCH "$(mktemp -d)/archives"`
with the release branch in place of BRANCH. If an upload fails, rerun the
failed job. CI skips identical versions, rejects different files at the
same version and refuses to move a tag backwards. Wait for Metal packages
to reach npm before merging Dashi changes that depend on them.

## Verify locally

On Linux with GNU tar, xz, Bun, Rust, and [the host build
dependencies](docs/metal.md), run from the repository root

```sh
version=$(bun scripts/metal-source.ts version)
archive="dist/mirin-metal-$version-source.tar.xz"
bun scripts/metal-source.ts pack dist
bun scripts/metal-source.ts verify "$archive"
bun scripts/write-sha256.ts "$archive"
```

Packing reads tracked source from `HEAD` and fetches dependencies to
vendor. Verification builds in a temporary directory with an empty
`CARGO_HOME` and Cargo's offline mode. Where the kernel permits it, the
build also runs in an isolated network namespace. The `.sha256` file
contains just the hexadecimal digest.
