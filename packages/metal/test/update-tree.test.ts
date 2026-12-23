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
import { packRequests } from "../src/lib/update-tree-stage.ts";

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

const mebibyte = 1024 ** 2;

/** Three objects behind their index, served like GitHub serves a release file. */
async function packed(release: unknown = "0.2.0") {
  const files = [
    entry("Contents/a", "first"),
    entry("Contents/b", "second"),
    entry("Contents/c", "third"),
  ];
  const index = indexOf([...files, { ...entry("Contents/d", "first") }]);
  const pack = Buffer.concat([index, ...files.map((file) => file.packed)]);
  const { publicKey, manifest } = await signed(
    encode({
      version: 5,
      kind: "pack",
      appId: id,
      platform: process.platform,
      arch: process.arch,
      release,
      size: index.length,
      sha256: sha256(index),
      url: "https://example.invalid/v0.2.0/app.pack",
    }),
  );
  const ranges: string[] = [];
  const answer = (init: RequestInit): Response => {
    const range = new Headers(init.headers).get("range") ?? "";
    ranges.push(range);
    const [, from = 0, to = 0] = /^bytes=(\d+)-(\d+)$/.exec(range)?.map(Number) ?? [];
    const headers = { "content-range": `bytes ${from}-${to}/${pack.length}` };
    return new Response(new Uint8Array(pack.subarray(from, to + 1)), { status: 206, headers });
  };
  return { files, index, publicKey, manifest, ranges, answer };
}

const spans = (start: number, ...sizes: number[]): string =>
  `bytes=${start}-${start + sizes.reduce((sum, size) => sum + size, 0) - 1}`;

test.skipIf(!mac)("a pack arrives in one request and resumes with what is missing", async () => {
  const { files, index, publicKey, manifest, ranges, answer } = await packed();
  const [a = 0, b = 0, c = 0] = files.map(({ object }) => object.size);
  let respond = answer;
  const candidate = await checkPinnedUpdate(
    { appId: id, currentRelease: 7, publicKey, manifestUrl: "https://example.invalid/latest" },
    dir,
    async (url, init) => (url.endsWith("/latest") ? Response.json(manifest) : respond(init)),
  );
  if (!candidate) throw new Error("Expected an update");
  expect(candidate.release).toBe("0.2.0");

  // The connection drops inside the second object.
  respond = (init) => {
    const whole = answer(init);
    if (ranges.length === 1) return whole;
    const cut = new Uint8Array(files.flatMap(({ packed }) => [...packed]).slice(0, a + 3));
    return new Response(cut, { status: 206, headers: whole.headers });
  };
  await expect(candidate.stage()).rejects.toThrow("Incomplete");
  expect(ranges).toEqual([spans(0, index.length), spans(index.length, a, b, c)]);

  ranges.length = 0;
  respond = answer;
  const seen: { received: number; total: number }[] = [];
  const folder = await candidate.stage((progress) => seen.push(progress));
  expect(ranges).toEqual([spans(index.length + a, b, c)]);
  expect(seen.at(-1)).toEqual({ received: b + c, total: b + c });
  expect((await readdir(folder)).sort()).toEqual(
    [...files.map(({ object }) => object.sha256), "index.json"].sort(),
  );
});

test("a pack skips what the application holds", () => {
  const files = ["a", "b", "c", "d", "e"].map((name) => entry(`Contents/${name}`, name.repeat(9)));
  const index = parseTree(indexOf(files), mebibyte);
  const held = files[1]?.object.sha256;
  const remote = { url: "https://example.invalid/pack", offset: 0, size: 100, sha256: "" };
  const requests = packRequests(remote, index, ({ sha256 }) => sha256 !== held);
  const sizes = files.map(({ object }) => object.size);
  expect(requests.map(({ offset, objects }) => [offset, objects.length])).toEqual([
    [100, 1],
    [100 + (sizes[0] ?? 0) + (sizes[1] ?? 0), 3],
  ]);
});

test.skipIf(!mac)("a pack is refused from a server that ignores or changes the range", async () => {
  const { publicKey, manifest, answer } = await packed();
  const check = (respond: (init: RequestInit) => Response) =>
    checkPinnedUpdate(
      {
        appId: id,
        currentRelease: "0.1.9",
        publicKey,
        manifestUrl: "https://example.invalid/latest",
      },
      dir,
      async (url, init) => (url.endsWith("/latest") ? Response.json(manifest) : respond(init)),
    ).then((candidate) => candidate?.stage());
  await expect(check(() => new Response("everything"))).rejects.toThrow("partial downloads");
  await expect(check((init) => new Response(answer(init).body, { status: 206 }))).rejects.toThrow(
    "Unexpected update response (206)",
  );
  await expect(
    check((init) => {
      const headers = { "content-range": "bytes 1-9/99" };
      return new Response(answer(init).body, { status: 206, headers });
    }),
  ).rejects.toThrow("Unexpected update response (206)");
});

test("only a pack carries a version", async () => {
  for (const release of [2, "2", "v0.2.0"]) {
    const { publicKey, manifest } = await packed(release);
    const options = { appId: id, currentRelease: 1, publicKey, manifestUrl: "https://a.invalid/x" };
    await expect(
      checkPinnedUpdate(options, dir, async () => Response.json(manifest)),
    ).rejects.toThrow("Invalid release");
  }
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

const kinds = [
  // The index, the driver, the note, the signature's resource list.
  { kind: "tree", release: "2", file: "index.json", requests: 4 },
  // The last two are neighbours in the pack.
  { kind: "pack", release: "0.2.0", file: "application.pack", requests: 3 },
];

test.skipIf(!mac || !process.geteuid?.()).each(kinds)(
  "a $kind release replaces an application with its own resources, fetching only what changed",
  async ({ kind, release: number, file, requests }) => {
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

    const url = `https://example.invalid/tree/${file}`;
    const args = [release, "--id", id, "--url", url, "--out"];
    const bundle = [...args, join(dir, "fixed"), "--release", "2"];
    await expect(packUpdate(bundle)).rejects.toThrow("Unexpected");
    await packUpdate([...args, join(dir, "packed"), "--kind", kind, "--release", number]);
    expect((await readdir(join(dir, "packed"))).sort()).toEqual(
      kind === "pack" ? [file, "payload.json"] : ["index.json", "objects", "payload.json"],
    );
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
    expect(out.trim()).toBe(`rejected changed host\nrequested ${requests}\na new note`);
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

test.skipIf(!mac || !process.geteuid?.())(
  "an application that uses createUpdater replaces itself",
  async () => {
    const root = join(dir, "Original.app");
    const release = join(dir, "Updated.app");
    const source = join(dir, "new.ts");
    await writeFile(source, `console.log("the new version");`);
    const host = "/usr/bin/true";
    const entry = join(import.meta.dir, "fixtures/updater.ts");
    await buildApplication({ id, entry, host, output: root, version: "0.1.0" });
    await buildApplication({ id, entry: source, host, output: release });
    const url = "https://example.invalid/v0.2.0/app.pack";
    const packing = ["--id", id, "--release", "0.2.0", "--kind", "pack", "--url", url, "--out"];
    await packUpdate([release, ...packing, join(dir, "packed")]);
    const { publicKey, manifest } = await signed(await readFile(join(dir, "packed/payload.json")));
    await writeFile(join(dir, "manifest.json"), JSON.stringify(manifest));
    const app = Bun.spawn([join(root, "Contents/MacOS/app")], {
      env: {
        ...process.env,
        HOME: dir,
        MIRIN_TEST_UPDATE_KEY: publicKey,
        MIRIN_TEST_RELEASE: dir,
      },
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
    expect(out.trim()).toBe("checking downloading ready installing\nthe new version");
    expect(await readdir(`${root}.previous`)).toEqual(["Original.app"]);
  },
  90_000,
);
