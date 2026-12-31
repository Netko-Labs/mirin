/** The npm packages that carry `mirin-metal-host`, all at the crate's version. */

export const HOST = "@mirinjs/metal-host";

export const TARGETS = {
  "darwin-arm64": { os: "darwin", cpu: "arm64" },
  "darwin-x64": { os: "darwin", cpu: "x64" },
  "linux-arm64": { os: "linux", cpu: "arm64" },
  "linux-x64": { os: "linux", cpu: "x64" },
  "win32-x64": { os: "win32", cpu: "x64" },
} as const;
export type Target = keyof typeof TARGETS;
export const targets = Object.keys(TARGETS) as Target[];

export function parseTarget(name: string | undefined): Target {
  const target = targets.find((known) => known === name);
  if (!target) throw new Error(`Unknown host target ${name}. Expected ${targets.join(", ")}`);
  return target;
}

export function crateVersion(manifest: string): string {
  const crate = (Bun.TOML.parse(manifest) as { package?: { name?: unknown; version?: unknown } })
    .package;
  if (
    crate?.name !== "mirin-metal" ||
    typeof crate.version !== "string" ||
    !/^\d+\.\d+\.\d+-alpha\.\d+$/.test(crate.version)
  )
    throw new Error("Expected mirin-metal on the alpha prerelease line");
  return crate.version;
}

const shared = {
  license: "MIT",
  homepage: "https://github.com/Netko-Labs/mirin#readme",
  repository: {
    type: "git",
    url: "git+https://github.com/Netko-Labs/mirin.git",
    directory: "packages/metal-host",
  },
  bugs: "https://github.com/Netko-Labs/mirin/issues",
  publishConfig: { access: "public", tag: "next" },
};

export const binaryName = (target: Target) =>
  target === "win32-x64" ? "mirin-metal-host.exe" : "mirin-metal-host";

export function platformManifest(target: Target, version: string): Record<string, unknown> {
  const { os, cpu } = TARGETS[target];
  return {
    name: `${HOST}-${target}`,
    version,
    description: `The ${target} binary of ${HOST}`,
    os: [os],
    cpu: [cpu],
    ...(os === "linux" ? { libc: ["glibc"] } : {}),
    files: [binaryName(target), "THIRD-PARTY-LICENSES.txt"],
    ...shared,
  };
}

/** The checked-in manifest is private and has no version, so nobody publishes it without its hosts. */
export function mainManifest(source: string, version: string): Record<string, unknown> {
  const { private: _, name, ...rest } = JSON.parse(source);
  if (name !== HOST) throw new Error(`Expected ${HOST}`);
  return {
    name,
    version,
    ...rest,
    optionalDependencies: Object.fromEntries(targets.map((t) => [`${HOST}-${t}`, version])),
    ...shared,
  };
}

/** What npm says about a package: undefined before its first release. */
export type Release = { versions: string[]; next: string | undefined };

/** A stale branch has nothing to build. Publishing over a newer `next` is an error instead. */
export function isReleaseNeeded(version: string, npm: Release | undefined): boolean {
  if (npm?.versions.includes(version)) return false;
  return !npm?.next || Bun.semver.order(version, npm.next) > 0;
}

/** Platforms first: a consumer never sees a main package whose hosts are missing. */
export function publishOrder(version: string): { name: string; file: string }[] {
  const file = (name: string) => `${name.slice(1).replace("/", "-")}-${version}.tgz`;
  return [...targets.map((target) => `${HOST}-${target}`), HOST].map((name) => ({
    name,
    file: file(name),
  }));
}
