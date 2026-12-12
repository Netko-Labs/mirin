# Releasing Mirin Metal

A `v*` tag publishes a GitHub release with the source for
`mirin-metal-host` and a SHA-256 checksum. The archive contains the Rust
crate, its local forks, the license, build instructions, and vendored
dependencies for offline builds. The TypeScript packages have their own
versions and stay out of the release archive.

## Prepare the version

Choose an unused version. Earlier releases already occupy some
`v0.1.0-alpha.*` tags. Update `version` in
`packages/mirin-metal/package.json` and refresh its workspace entry in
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
