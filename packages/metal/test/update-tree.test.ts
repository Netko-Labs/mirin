import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  chmod,
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  readlink,
  realpath,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { buildApplication } from "../src/lib/build-application.ts";
import { checkPinnedUpdate } from "../src/lib/update-check.ts";
import { packUpdate } from "../src/lib/update-pack.ts";
import { removePrevious } from "../src/lib/update-previous.ts";
import { parseTree, type TreeFile, type TreeLink } from "../src/lib/update-tree.ts";
import { heldContents, treeMatches, writeTree } from "../src/lib/update-tree-files.ts";

const mac = process.platform === "darwin";
const id = "test.mirin.driver";
let dir: string;

beforeEach(async () => {
  dir = await realpath(await mkdtemp(join(tmpdir(), "Mirin tree ")));
});
afterEach(() => rm(dir, { recursive: true, force: true }));

const sha256 = (bytes: string | Uint8Array): string =>
  new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
const encode = (value: unknown): Uint8Array => new TextEncoder().encode(JSON.stringify(value));

function entry(path: string, text: string, executable = false): TreeFile & { packed: Uint8Array } {
  const packed = Bun.zstdCompressSync(text);
  const object = { size: packed.length, sha256: sha256(packed) };
  return { path, size: text.length, sha256: sha256(text), executable, object, packed };
}

function indexOf(files: TreeFile[], links: TreeLink[] = []): Uint8Array {
  return encode({
    files: files.map(({ path, size, sha256, executable, object }) => ({
      path,
      size,
      sha256,
      executable,
      object,
    })),
    links,
  });
}

async function signed(payload: Uint8Array) {
  const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  if (!("publicKey" in keys)) throw new Error("Expected a key pair");
  const signature = await crypto.subtle.sign("Ed25519", keys.privateKey, new Uint8Array(payload));
  return {
    publicKey: Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("base64"),
    manifest: {
      payload: Buffer.from(payload).toString("base64"),
      signature: Buffer.from(signature).toString("base64"),
    },
  };
}

test("an index names only files and links inside the application, once each", () => {
  const file = entry("Contents/MacOS/app", "app", true);
  const parse = (files: TreeFile[], links: TreeLink[] = []) =>
    parseTree(indexOf(files, links), 1024);
  const current = { path: "Contents/F/Versions/Current", target: "42.0" };
  const inside = [current, { path: "Contents/F/Names", target: "Versions/Current/Names" }];
  expect(parse([file], inside).links).toEqual(inside);
  expect(
    parse([file], [{ path: "Contents/F/A/up", target: "../../MacOS/app" }]).links,
  ).toHaveLength(1);
  for (const path of [
    "app",
    "/Contents/app",
    "Contents",
    "Contents/",
    "Contents/../app",
    "Contents/./app",
    "Contents//app",
    "Contents/\u00e9",
    "Contents/a\nb",
  ])
    expect(() => parse([{ ...file, path }])).toThrow("Unsafe path");
  for (const target of ["/etc", "../..", "../../../x", "a/../../../..", "", "a//b", "."])
    expect(() => parse([file], [{ path: "Contents/F/link", target }])).toThrow("Unsafe link");
  expect(() => parse([file, { ...file, path: "Contents/macos/APP" }])).toThrow("Repeated");
  expect(() => parse([{ ...file, path: "Contents/F/Versions/Current/app" }], [current])).toThrow(
    "holds another",
  );
  expect(() => parse([{ ...file, size: 1025 }])).toThrow("size limit");
  expect(() => parse([{ ...file, size: -1 }])).toThrow("Invalid content");
  expect(() => parse([{ ...file, sha256: "../x" }])).toThrow("Invalid content");
  expect(() => parse([])).toThrow("Invalid release index");
  expect(() => parseTree(encode({ files: [], links: [], script: "x" }), 1024)).toThrow();
});

test.skipIf(process.platform === "win32")(
  "a tree reuses installed content by its bytes and refuses anything extra",
  async () => {
    const kept = entry("Contents/New/kept", "the same bytes");
    const added = entry("Contents/MacOS/app", "new driver", true);
    const index = parseTree(
      indexOf([kept, added], [{ path: "Contents/link", target: "New/kept" }]),
      1024,
    );
    const installed = join(dir, "Installed.app");
    await mkdir(join(installed, "Contents/Old"), { recursive: true });
    await writeFile(join(installed, "Contents/Old/name"), "the same bytes", { mode: 0o600 });
    const held = await heldContents(installed, index);
    expect([...held.keys()]).toEqual([kept.sha256]);

    const objects = join(dir, "objects");
    await mkdir(objects);
    await writeFile(join(objects, added.object.sha256), added.packed);
    const next = join(dir, "Next.app");
    await mkdir(next);
    await writeTree(next, index, held, objects);
    expect(await treeMatches(next, index)).toBe(true);
    expect(await readFile(join(next, "Contents/link"), "utf8")).toBe("the same bytes");

    await writeFile(join(next, "Contents/extra"), "");
    expect(await treeMatches(next, index)).toBe(false);
    await rm(join(next, "Contents/extra"));
    await mkdir(join(next, "Contents/empty"));
    expect(await treeMatches(next, index)).toBe(false);
    await rm(join(next, "Contents/empty"), { recursive: true });
    await chmod(join(next, "Contents/New/kept"), 0o755);
    expect(await treeMatches(next, index)).toBe(false);
    await chmod(join(next, "Contents/New/kept"), 0o644);
    await writeFile(join(next, "Contents/New/kept"), "THE same bytes");
    expect(await treeMatches(next, index)).toBe(false);

    const bomb = { ...added, size: 3 };
    const other = join(dir, "Other.app");
    await mkdir(other);
    await expect(
      writeTree(other, parseTree(indexOf([bomb]), 1024), new Map(), objects),
    ).rejects.toThrow("signed size");
  },
);

test.skipIf(!mac)("staging resumes after a failure and reports its progress", async () => {
  const files = [entry("Contents/a", "first"), entry("Contents/b", "second")];
  const index = indexOf(files);
  const { publicKey, manifest } = await signed(
    encode({
      version: 4,
      kind: "tree",
      appId: id,
      platform: process.platform,
      arch: process.arch,
      release: 2,
      size: index.length,
      sha256: sha256(index),
      url: "https://example.invalid/mac/2.json",
    }),
  );
  const objects = new Map(files.map(({ object, packed }) => [object.sha256, packed]));
  const requested: string[] = [];
  let broken = files[1]?.object.sha256;
  const candidate = await checkPinnedUpdate(
    { appId: id, currentRelease: 1, publicKey, manifestUrl: "https://example.invalid/latest" },
    dir,
    async (url) => {
      if (url.endsWith("/latest")) return Response.json(manifest);
      requested.push(new URL(url).pathname);
      if (url.endsWith("/2.json")) return new Response(new Uint8Array(index));
      const name = url.split("/").at(-1) ?? "";
      return name === broken
        ? new Response("changed")
        : new Response(new Uint8Array(objects.get(name) ?? []));
    },
  );
  if (!candidate) throw new Error("Expected an update");
  expect(candidate.installAndRestart).toBeUndefined();
  const older = join(dir, "updates", `tree-${"0".repeat(64)}`);
  await mkdir(join(dir, "updates"), { mode: 0o700 });
  await mkdir(older);
  await expect(candidate.stage()).rejects.toThrow();
  expect(await readdir(older)).toEqual([]);
  expect(requested).toHaveLength(3);
  requested.length = 0;
  const [first, second] = files;
  broken = undefined;
  const seen: unknown[] = [];
  const folder = await candidate.stage((progress) => seen.push(progress));
  expect(requested).toEqual([`/mac/objects/${second?.object.sha256}`]);
  const total = second?.object.size;
  expect(seen[0]).toEqual({ received: 0, total });
  expect(seen.at(-1)).toEqual({ received: total, total });
  expect(await readdir(join(dir, "updates"))).toEqual([basename(folder)]);
  expect((await readdir(folder)).sort()).toEqual(
    [first?.object.sha256 ?? "", second?.object.sha256 ?? "", "index.json"].sort(),
  );
});

async function sign(app: string): Promise<void> {
  const signer = Bun.spawn(["/usr/bin/codesign", "--force", "--sign", "-", app], {
    stderr: "ignore",
  });
  if ((await signer.exited) !== 0) throw new Error("Could not sign the test application");
}

async function furnish(app: string, note: string): Promise<void> {
  const resources = join(app, "Contents/Resources");
  await mkdir(join(resources, "Versions/A"), { recursive: true });
  await writeFile(join(resources, "Versions/A/engine.bin"), "engine ".repeat(50_000));
  await symlink("Versions/A/engine.bin", join(resources, "engine"));
  await writeFile(join(resources, "note.txt"), note);
  await sign(app);
}

test.skipIf(!mac || !process.geteuid?.())(
  "a tree release replaces an application with its own resources, fetching only what changed",
  async () => {
    const root = join(dir, "Original.app");
    const release = join(dir, "Updated.app");
    const source = join(dir, "new.ts");
    await writeFile(
      source,
      `import { join } from "node:path";
      const resources = join(process.execPath, "../../Resources");
      console.log(await Bun.file(join(resources, "note.txt")).text());`,
    );
    const host = "/usr/bin/true";
    const fixture = join(import.meta.dir, "fixtures/update-driver.ts");
    await buildApplication({ id, entry: fixture, host, output: root });
    await buildApplication({ id, entry: source, host, output: release });
    await furnish(root, "old");
    await furnish(release, "a new note");

    const url = "https://example.invalid/tree/index.json";
    const args = [release, "--id", id, "--release", "2", "--url", url, "--out"];
    await expect(packUpdate([...args, join(dir, "fixed")])).rejects.toThrow("Unexpected");
    await packUpdate([...args, join(dir, "packed"), "--kind", "tree"]);
    const { publicKey, manifest } = await signed(await readFile(join(dir, "packed/payload.json")));
    await writeFile(join(dir, "manifest.json"), JSON.stringify(manifest));

    const app = Bun.spawn([join(root, "Contents/MacOS/app")], {
      cwd: dir,
      env: { ...process.env, MIRIN_TEST_UPDATE_KEY: publicKey, MIRIN_TEST_BUNDLE: "1" },
      stdout: "pipe",
      stderr: "pipe",
      timeout: 45_000,
    });
    const [code, out, err] = await Promise.all([
      app.exited,
      new Response(app.stdout).text(),
      new Response(app.stderr).text(),
    ]);
    if (code !== 0) throw new Error(err);
    // The index, the driver, the note, the signature's resource list.
    expect(out.trim()).toBe("rejected changed host\nrequested 4\na new note");
    expect(await readlink(join(root, "Contents/Resources/engine"))).toBe("Versions/A/engine.bin");
    const previous = `${root}.previous`;
    const note = join(previous, "Original.app/Contents/Resources/note.txt");
    expect(await readFile(note, "utf8")).toBe("old");

    const cache = join(dir, "cache");
    await writeFile(join(previous, "keep"), "not ours");
    await expect(removePrevious(root, cache)).rejects.toThrow("Expected only");
    await rm(join(previous, "keep"));
    expect(await removePrevious(root, cache)).toBe(true);
    expect(await removePrevious(root, cache)).toBe(false);
    expect(await readdir(cache)).toEqual([]);
  },
  90_000,
);
