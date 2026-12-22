import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdtempSync, readdirSync, rmSync, statSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { checkPinnedUpdate } from "../src/lib/update-check.ts";
import { isNewer, isVersion } from "../src/lib/update-release.ts";
import { checkForUpdate, githubReleases, type UpdateOptions } from "../src/updates.ts";

const files = new TextEncoder().encode("test package");
const release = {
  version: 1,
  appId: "test.mirin.editor",
  platform: process.platform,
  arch: process.arch,
  release: 4,
  size: files.byteLength,
  sha256: new Bun.CryptoHasher("sha256").update(files).digest("hex"),
  url: "https://cdn.example.invalid/download/unsafe.exe",
};

let options: UpdateOptions;
let key: CryptoKey;
let cache: string;

function base64(bytes: ArrayBuffer | Uint8Array): string {
  return btoa(String.fromCharCode(...new Uint8Array(bytes)));
}

beforeEach(async () => {
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  if (!("publicKey" in pair)) throw new Error("Expected a signing key pair");
  key = pair.privateKey;
  options = {
    appId: release.appId,
    currentRelease: 3,
    manifestUrl: "https://example.invalid/update",
    publicKey: base64(await crypto.subtle.exportKey("raw", pair.publicKey)),
  };
  cache = mkdtempSync(join(tmpdir(), "mirin-update-"));
});

afterEach(() => rmSync(cache, { recursive: true, force: true }));

async function signed(changes: Record<string, unknown> = {}) {
  const bytes = new TextEncoder().encode(JSON.stringify({ ...release, ...changes }));
  const signature = await crypto.subtle.sign("Ed25519", key, bytes);
  return { payload: base64(bytes), signature: base64(signature) };
}

function splitResponse(bytes: Uint8Array): Response {
  return new Response(
    new ReadableStream({
      start(controller) {
        controller.enqueue(bytes.slice(0, 3));
        controller.enqueue(bytes.slice(3));
        controller.close();
      },
    }),
  );
}

test("verify before exposing an update and stage only after explicit approval", async () => {
  const manifest = await signed();
  const requested: string[] = [];
  const candidate = await checkPinnedUpdate(options, cache, async (url, init) => {
    requested.push(url);
    expect(init.redirect).toBe("manual");
    expect(init.credentials).toBe("omit");
    expect(init.decompress).toBe(false);
    return url === options.manifestUrl ? Response.json(manifest) : splitResponse(files);
  });
  expect(requested).toEqual([options.manifestUrl]);
  expect(readdirSync(cache)).toEqual([]);
  if (!candidate) throw new Error("Missing update");
  expect(candidate.installAndRestart).toBeUndefined();
  expect(candidate.release).toBe(4);
  expect(candidate.sha256).toBe(release.sha256);
  const staging = candidate.stage();
  expect(candidate.stage()).toBe(staging);
  const path = await staging;
  expect(requested).toEqual([options.manifestUrl, release.url]);
  expect(dirname(path)).toBe(join(cache, "updates"));
  expect(path.endsWith(".bin")).toBe(true);
  expect(await Bun.file(path).bytes()).toEqual(files);
  if (process.platform !== "win32") {
    expect(statSync(path).mode & 0o777).toBe(0o600);
    expect(statSync(dirname(path)).mode & 0o777).toBe(0o700);
  }
});

test("Linux driver updates require the exact signed declaration and a compiled app", async () => {
  const driver = { version: 2, kind: "linux-driver", hostSha256: "a".repeat(64) };
  for (const bad of [
    { version: 2 },
    { ...driver, version: 1 },
    { ...driver, kind: "package" },
    { ...driver, hostSha256: "invalid" },
    { ...driver, command: "another program" },
    { ...driver, path: "/another/location" },
  ]) {
    const envelope = await signed(bad);
    await expect(
      checkPinnedUpdate(options, cache, async () => Response.json(envelope)),
    ).rejects.toThrow();
  }
  const envelope = await signed(driver);
  const request = checkPinnedUpdate(options, cache, async () => Response.json(envelope));
  if (process.platform === "linux") {
    const candidate = await request;
    // Even a valid Linux payload cannot install from an unpackaged Bun script.
    expect(candidate?.release).toBe(4);
    expect(candidate?.installAndRestart).toBeUndefined();
  } else await expect(request).rejects.toThrow();
});

test("whole application releases accept only signed component lengths for this platform", async () => {
  const sizes = process.platform === "darwin" ? [3, 3, 3, 3] : [6, 6];
  const bundle = { version: 3, kind: "bundle", sizes };
  for (const fields of [
    { ...bundle, kind: "linux-driver" },
    { ...bundle, paths: ["app"] },
    { ...bundle, hostSha256: "b".repeat(64) },
    { ...bundle, sizes: [12] },
    { ...bundle, sizes: sizes.map(() => 0) },
    { ...bundle, size: 14 },
    { ...bundle, version: 2 },
  ]) {
    const manifest = await signed(fields);
    await expect(
      checkPinnedUpdate(options, cache, async () => Response.json(manifest)),
    ).rejects.toThrow();
  }
  const manifest = await signed(bundle);
  const request = checkPinnedUpdate(options, cache, async () => Response.json(manifest));
  if (process.platform === "darwin" || process.platform === "linux") {
    const candidate = await request;
    expect(candidate?.release).toBe(4);
    expect(candidate?.installAndRestart).toBeUndefined();
  } else await expect(request).rejects.toThrow();
});

test("reject malformed update settings locally", async () => {
  for (const patch of [
    { appId: "../bad" },
    { manifestUrl: "http://example.invalid/update" },
    { manifestUrl: "https://user@example.invalid/update" },
    { publicKey: "invalid" },
    { maxBytes: 0 },
    { maxBytes: 3 * 1024 ** 3 },
    { currentRelease: -1 },
    { currentRelease: "1.0" },
  ]) {
    await expect(checkForUpdate({ ...options, ...patch })).rejects.toThrow();
  }
});

test("older and equal releases do not produce a candidate", async () => {
  for (const n of [2, 3]) {
    const envelope = await signed({ release: n });
    expect(await checkPinnedUpdate(options, cache, async () => Response.json(envelope))).toBeNull();
  }
});

test("tampering, another key or a malformed envelope cannot authorize a download", async () => {
  const envelope = await signed();
  const other = await signed({ release: 5 });
  for (const bad of [
    { ...envelope, payload: other.payload },
    { ...envelope, signature: other.signature },
    { ...envelope, signature: "" },
    { ...envelope, publicKey: options.publicKey },
    { ...envelope, payload: `${envelope.payload} ` },
  ]) {
    await expect(
      checkPinnedUpdate(options, cache, async () => Response.json(bad)),
    ).rejects.toThrow();
  }
  const another = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  if (!("publicKey" in another)) throw new Error("Expected a signing key pair");
  const publicKey = base64(await crypto.subtle.exportKey("raw", another.publicKey));
  await expect(
    checkPinnedUpdate({ ...options, publicKey }, cache, async () => Response.json(envelope)),
  ).rejects.toThrow("signature");
});

test("signature alone cannot authorize another target, oversized or ill-formed artifacts", async () => {
  for (const change of [
    { appId: "another.app" },
    { version: 2 },
    { platform: "unknown" },
    { arch: "unknown" },
    { release: 3.5 },
    { url: "http://example.invalid/file" },
    { url: "file:///tmp/launch" },
    { url: "https://example.invalid/file#fragment" },
    { size: 0 },
    { size: 257 * 1024 ** 2 },
    { sha256: "wrong" },
    { filename: "../surprise" },
  ]) {
    const envelope = await signed(change);
    await expect(
      checkPinnedUpdate(options, cache, async () => Response.json(envelope)),
    ).rejects.toThrow();
  }
  expect(readdirSync(cache)).toEqual([]);
});

const redirect = (location: string, status = 302): Response =>
  new Response(null, { status, headers: { location } });

test("follow a few redirects, over HTTPS only", async () => {
  const manifest = await signed();
  const requested: string[] = [];
  const candidate = await checkPinnedUpdate(options, cache, async (url, init) => {
    requested.push(url);
    expect(init.credentials).toBe("omit");
    if (url.endsWith("/update")) return redirect("/releases/latest.json", 301);
    if (url.endsWith("/latest.json")) return redirect("https://cdn.example.invalid/x?sig=a%2Bb");
    return Response.json(manifest);
  });
  expect(candidate?.release).toBe(4);
  expect(requested).toEqual([
    options.manifestUrl,
    "https://example.invalid/releases/latest.json",
    "https://cdn.example.invalid/x?sig=a%2Bb",
  ]);
  for (const location of [
    "http://example.invalid/update",
    "file:///etc/hosts",
    "//user:secret@example.invalid/update",
  ])
    await expect(checkPinnedUpdate(options, cache, async () => redirect(location))).rejects.toThrow(
      /HTTPS|credentials/,
    );
  let hops = 0;
  const loop = checkPinnedUpdate(options, cache, async (url) => {
    hops++;
    return redirect(url);
  });
  await expect(loop).rejects.toThrow("Too many");
  expect(hops).toBe(6);
});

test("versions follow semantic versioning and come after every number", async () => {
  const ordered = [1, 42, "0.1.0", "0.2.0-alpha.2", "0.2.0-alpha.10", "0.2.0", "0.10.0", "1.0.0"];
  for (const [i, release] of ordered.entries())
    for (const [j, other] of ordered.entries()) expect(isNewer(release, other)).toBe(i > j);
  for (const bad of ["1", "1.0", "v1.0.0", "01.0.0", "1.0.0+5", "1.0.0-", "1.0.0-a..b", "", 1])
    expect(isVersion(bad)).toBe(false);
});

test("a GitHub address names this platform's file in the latest release", () => {
  expect(githubReleases("Netko-Labs/toasti")).toBe(
    `https://github.com/Netko-Labs/toasti/releases/latest/download/latest-${process.platform}-${process.arch}.json`,
  );
  for (const bad of ["toasti", "a/b/c", "../x", "a/..", "a/b?c", "https://github.com/a/b", "/"])
    expect(() => githubReleases(bad)).toThrow("owner/name");
});

test("cap both the declared and actual manifest sizes", async () => {
  for (const response of [
    new Response("{}", { headers: { "content-length": "17000" } }),
    splitResponse(new Uint8Array(16 * 1024 + 1)),
  ]) {
    await expect(checkPinnedUpdate(options, cache, async () => response)).rejects.toThrow();
  }
});

test("clean up rejected downloads and retry without exposing unverified data", async () => {
  const envelope = await signed();
  const responses = [
    new Response("missing", { status: 404 }),
    new Response(files, { headers: { "content-encoding": "gzip" } }),
    splitResponse(new Uint8Array(release.size + 1)),
    splitResponse(files.slice(1)),
    splitResponse(new Uint8Array(release.size)),
    splitResponse(files),
  ];
  const candidate = await checkPinnedUpdate(options, cache, async (url) => {
    if (url === options.manifestUrl) return Response.json(envelope);
    const response = responses.shift();
    if (!response) throw new Error("Unexpected request");
    return response;
  });
  if (!candidate) throw new Error("Missing update");
  for (let i = 0; i < 5; i++) {
    await expect(candidate.stage()).rejects.toThrow();
    expect(readdirSync(join(cache, "updates"))).toEqual([]);
  }
  expect(await Bun.file(await candidate.stage()).bytes()).toEqual(files);
});

test.skipIf(process.platform === "win32")("do not stage through a symlink", async () => {
  const manifest = await signed();
  const candidate = await checkPinnedUpdate(options, cache, async () => Response.json(manifest));
  if (!candidate) throw new Error("Missing update");
  symlinkSync(cache, join(cache, "updates"));
  await expect(candidate.stage()).rejects.toThrow("Invalid application directory");
});
