import { expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, realpath, rm, stat, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { buildApplication } from "../src/lib/build-application.ts";
import { exchangeBundle } from "../src/lib/update-bundle.ts";
import { inspectLayout, unpackBundle, validSizes } from "../src/lib/update-layout.ts";
import { packUpdate, parsePack } from "../src/lib/update-pack.ts";

const posix = process.platform === "linux" || process.platform === "darwin";
const id = "test.mirin.driver";
const flags = ["--id", id, "--url", "https://example.invalid/bundle", "--release", "2"];
const digest = async (path: string): Promise<string> =>
  new Bun.CryptoHasher("sha256").update(await readFile(path)).digest("hex");

test("publisher options and component lengths are bounded", () => {
  for (const release of ["0", "-1", "1.5", "1e3", "9007199254740992"]) {
    expect(() => parsePack(["App", ...flags.slice(0, -1), release, "--out", "next"])).toThrow();
  }
  for (const args of [
    ["App", ...flags, "--out", "next", "--id", "other"],
    ["App", ...flags, "--out", "next", "--command", "run"],
    ["App", ...flags, "--out", "next"].map((v) => (v === id ? "../root" : v)),
    ["App", ...flags, "--out", "next"].map((v) => v.replace("https:", "http:")),
  ])
    expect(() => parsePack(args)).toThrow();
  expect(validSizes([4, 5, 6, 7], 22, "darwin")).toBe(true);
  expect(validSizes([4, 5], 9, "linux")).toBe(true);
  for (const sizes of [null, [2, 2], [0, 9], [5.5, 3.5], [1, "8"], [1, 1, 7]]) {
    expect(validSizes(sizes, 9, "linux")).toBe(false);
  }
  expect(validSizes([1, 1, 2 ** 23, 1], 2 ** 23 + 3, "darwin")).toBe(false);
});

test.skipIf(!posix)(
  "do not unpack symlinks, unverified bytes or unlisted application files",
  async () => {
    const dir = await mkdtemp(join(tmpdir(), "metal-reject-"));
    try {
      const path = join(dir, "artifact");
      const sizes = process.platform === "darwin" ? [1, 1, 1, 1] : [2, 2];
      const release = { sizes, size: 4, sha256: "0".repeat(64) };
      await writeFile(path, "test");
      await expect(unpackBundle(path, join(dir, "out"), release)).rejects.toThrow("verification");
      const alias = join(dir, "link");
      await symlink(path, alias);
      await expect(unpackBundle(alias, join(dir, "out2"), release)).rejects.toThrow();
      await expect(inspectLayout(dir, id)).rejects.toThrow();
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  },
);

test.skipIf(!posix)(
  "a failed exec exchanges the original directory back and an existing backup blocks updates",
  async () => {
    const dir = await mkdtemp(join(tmpdir(), "metal-swap-"));
    try {
      const root = join(dir, "Before.app");
      await mkdir(root);
      await writeFile(join(root, "version"), "one");
      const prepare = async (next: string): Promise<void> =>
        writeFile(join(next, "version"), "two");
      let attempts = 0;
      const apply = () =>
        exchangeBundle(
          root,
          prepare,
          async () => {},
          () => true,
          () => {
            attempts++;
            throw new Error("launch failed");
          },
        );
      await expect(apply()).rejects.toThrow("launch failed");
      expect(await readFile(join(root, "version"), "utf8")).toBe("one");
      await mkdir(`${root}.previous`);
      await writeFile(join(`${root}.previous`, "keep"), "backup");
      await expect(apply()).rejects.toThrow();
      expect(attempts).toBe(1);
      expect(await readFile(join(`${root}.previous`, "keep"), "utf8")).toBe("backup");
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  },
);

test.skipIf(!posix || !process.geteuid?.())(
  "a signed release replaces both binaries, preserves the old app and survives a veto",
  async () => {
    const mac = process.platform === "darwin";
    const dir = await realpath(await mkdtemp(join(tmpdir(), "Mirin install ")));
    try {
      const root = join(dir, "Original.app");
      const release = join(dir, "Updated.app");
      const packed = join(dir, "packed");
      const binary = join(mac ? "Contents/MacOS" : "", "app");
      const host = join(mac ? "Contents/MacOS" : "", "mirin-metal-host");
      await buildApplication({
        id,
        entry: join(import.meta.dir, "fixtures/update-driver.ts"),
        host: "/usr/bin/true",
        output: root,
      });
      const entry = join(dir, "new.ts");
      const resources = join(dir, "assets");
      await mkdir(resources);
      await writeFile(join(resources, "message.txt"), "new application");
      const packaged = join(import.meta.dir, "../src/packaged.ts");
      await writeFile(
        entry,
        `import { packagedResourcePath } from ${JSON.stringify(packaged)};
        console.log(await Bun.file(packagedResourcePath("message.txt")).text());`,
      );
      await buildApplication({
        id,
        entry,
        host: "/usr/bin/false",
        output: release,
        resources,
        name: "Mirin Test",
        scheme: "mirin-test",
        extension: "txt",
        mime: "text/plain",
      });
      await rm(resources, { recursive: true });
      if (!mac) expect((await stat(join(root, `${id}.desktop`))).mode & 0o022).toBe(0);
      const old = await digest(join(root, binary));
      const args = [release, ...flags, "--out", packed];
      await expect(packUpdate([...args.slice(0, -1), join(release, "output")])).rejects.toThrow(
        "outside",
      );
      await packUpdate(args);
      await expect(packUpdate(args)).rejects.toThrow();
      if (mac)
        await expect(packUpdate(args.map((v) => (v === id ? "other.example" : v)))).rejects.toThrow(
          "identity",
        );
      const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
      if (!("publicKey" in keys)) throw new Error("Expected a key pair");
      const payload = await readFile(join(packed, "payload.json"));
      const signature = await crypto.subtle.sign("Ed25519", keys.privateKey, payload);
      await writeFile(
        join(dir, "manifest.json"),
        JSON.stringify({
          payload: payload.toString("base64"),
          signature: Buffer.from(signature).toString("base64"),
        }),
      );
      const key = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString(
        "base64",
      );
      const proc = Bun.spawn([join(root, binary)], {
        cwd: dir,
        env: { ...process.env, MIRIN_TEST_UPDATE_KEY: key, MIRIN_TEST_BUNDLE: "1" },
        stdout: "pipe",
        stderr: "pipe",
        timeout: 45_000,
      });
      const [code, out, err] = await Promise.all([
        proc.exited,
        new Response(proc.stdout).text(),
        new Response(proc.stderr).text(),
      ]);
      if (code !== 0) throw new Error(err);
      expect(out.trim()).toBe("rejected changed host\nnew application");
      const backup = join(`${root}.previous`, basename(root));
      expect(await digest(join(backup, binary))).toBe(old);
      expect(await digest(join(backup, host))).toBe(await digest("/usr/bin/true"));
      expect(await digest(join(root, host))).toBe(await digest("/usr/bin/false"));
      expect(await digest(join(root, binary))).toBe(await digest(join(release, binary)));
      if (!mac) expect(await readFile(join(root, `${id}.desktop`), "utf8")).toContain(root);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  },
  90_000,
);
