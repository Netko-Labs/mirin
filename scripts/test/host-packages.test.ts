import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { hostPath } from "../../packages/metal-host/src/index.ts";
import { crateLicenses, linked } from "../lib/crate-licenses.ts";
import {
  crateVersion,
  isReleaseNeeded,
  mainManifest,
  parseTarget,
  platformManifest,
  publishOrder,
  targets,
} from "../lib/host-packages.ts";

const version = "0.1.0-alpha.5";
const root = join(import.meta.dir, "../..");

test("the crate's version is the only one, and stays on the alpha line", async () => {
  expect(crateVersion(`[package]\nname = "mirin-metal"\nversion = "${version}"`)).toBe(version);
  expect(() => crateVersion('[package]\nname = "mirin-metal"\nversion = "1.0.0"')).toThrow();
  expect(() => crateVersion(`[package]\nname = "other"\nversion = "${version}"`)).toThrow();
  const source = await Bun.file(join(root, "packages/metal-host/package.json")).json();
  expect(source).toMatchObject({ private: true });
  expect(source.version).toBeUndefined();
});

test("the main package pins one host per platform and drops its private mark", async () => {
  const source = await Bun.file(join(root, "packages/metal-host/package.json")).text();
  const manifest = mainManifest(source, version);
  expect(manifest.private).toBeUndefined();
  expect(manifest.publishConfig).toEqual({ access: "public", tag: "next" });
  expect(manifest.optionalDependencies).toEqual(
    Object.fromEntries(targets.map((target) => [`@mirinjs/metal-host-${target}`, version])),
  );
  expect(() => mainManifest('{"name":"@other/pkg"}', version)).toThrow();
});

test("a platform package installs on its own platform alone", () => {
  expect(platformManifest("linux-arm64", version)).toMatchObject({
    os: ["linux"],
    cpu: ["arm64"],
    libc: ["glibc"],
  });
  expect(platformManifest("darwin-arm64", version).libc).toBeUndefined();
  expect(platformManifest("win32-x64", version).files).toContain("mirin-metal-host.exe");
  expect(() => parseTarget("linux-riscv64")).toThrow();
});

test("build a version npm lacks, unless the branch is behind", () => {
  const older = "0.1.0-alpha.4";
  const newer = "0.1.0-alpha.6";
  expect(isReleaseNeeded(version, undefined)).toBe(true);
  expect(isReleaseNeeded(version, { versions: [older], next: older })).toBe(true);
  expect(isReleaseNeeded(version, { versions: [older, version], next: version })).toBe(false);
  expect(isReleaseNeeded(version, { versions: [newer], next: newer })).toBe(false);
});

test("the main package is published after every host it names", () => {
  const order = publishOrder(version).map(({ name }) => name);
  expect(order).toHaveLength(targets.length + 1);
  expect(order.at(-1)).toBe("@mirinjs/metal-host");
});

test("find an installed host, and name the package when it is missing", async () => {
  const folder = mkdtempSync(join(tmpdir(), "mirin-host-test-"));
  try {
    const installed = join(folder, "node_modules/@mirinjs/metal-host-linux-x64");
    await Bun.write(join(installed, "package.json"), '{"name":"@mirinjs/metal-host-linux-x64"}');
    expect(() => hostPath("linux-x64", folder)).toThrow("@mirinjs/metal-host-linux-x64");
    await Bun.write(join(installed, "mirin-metal-host"), "");
    expect(hostPath("linux-x64", folder)).toEndWith("metal-host-linux-x64/mirin-metal-host");
    expect(() => hostPath("sunos-x64", folder)).toThrow("No Metal host for sunos-x64");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("licenses cover linked crates, not build or test ones", async () => {
  const folder = mkdtempSync(join(tmpdir(), "mirin-licenses-"));
  const dep = (pkg: string, kind: string | null) => ({ pkg, dep_kinds: [{ kind }] });
  const crate = (id: string, license: string | null) => ({
    id,
    name: id,
    version: "1.0.0",
    license,
    repository: null,
    authors: ["Someone"],
    manifest_path: join(folder, id, "Cargo.toml"),
  });
  const metadata = {
    packages: [crate("root", "MIT"), crate("used", "Zlib"), crate("builder", null)],
    resolve: {
      root: "root",
      nodes: [
        { id: "root", deps: [dep("used", null), dep("builder", "build")] },
        { id: "used", deps: [] },
        { id: "builder", deps: [] },
      ],
    },
  };
  try {
    await Bun.write(join(folder, "root/Cargo.toml"), "");
    await Bun.write(join(folder, "used/LICENSE-ZLIB"), "zlib text");
    expect([...linked(metadata)].sort()).toEqual(["root", "used"]);
    const text = await crateLicenses(metadata);
    expect(text).toContain("used 1.0.0\n  Zlib\n  Someone");
    expect(text).toContain("zlib text");
    expect(text).not.toContain("builder");
    metadata.packages[1] = crate("used", null);
    expect(crateLicenses(metadata)).rejects.toThrow("used 1.0.0 names no license");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
