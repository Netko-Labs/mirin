import { open, rename, rm } from "node:fs/promises";
import { join } from "node:path";

import type { UpdateCandidate, UpdateOptions } from "../updates.ts";
import { privateDirectory } from "./private-directory.ts";
import { bundleInstaller } from "./update-bundle.ts";
import { validSizes } from "./update-layout.ts";
import { driverInstaller } from "./update-linux.ts";
import { windowsInstaller } from "./update-windows.ts";

type Download = (url: string, options: RequestInit & { decompress: false }) => Promise<Response>;
type Artifact = Pick<UpdateCandidate, "size" | "sha256" | "release"> & {
  url: string;
  hostSha256?: string;
  sizes?: number[];
};

const MANIFEST_LIMIT = 16 * 1024;
const MIB = 1024 * 1024;

export function updateUrl(value: unknown): string {
  if (typeof value !== "string" || !/^https:\/\/[^/]/i.test(value) || /[\s\\#]/.test(value)) {
    throw new Error("Expected an HTTPS update URL");
  }
  const url = new URL(value);
  if (url.username || url.password) throw new Error("Update URLs cannot contain credentials");
  return url.href;
}

function decodeBase64(value: unknown, size?: number): Uint8Array<ArrayBuffer> {
  if (typeof value !== "string" || !value || value.length > MANIFEST_LIMIT) {
    throw new Error("Expected base64 update data");
  }
  const raw = atob(value);
  if (btoa(raw) !== value || (size !== undefined && raw.length !== size)) {
    throw new Error("Invalid base64 update data");
  }
  return Uint8Array.from(raw, (character) => character.charCodeAt(0));
}

function record(bytes: Uint8Array, keys: string[], release = false): Record<string, unknown> {
  const value: unknown = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  if (typeof value !== "object" || value === null || Array.isArray(value))
    throw new Error("Invalid update manifest shape");
  const version = release && "version" in value ? value.version : undefined;
  const expected =
    version === 2
      ? [...keys, "kind", "hostSha256"]
      : version === 3
        ? [...keys, "kind", "sizes"]
        : keys;
  if (
    Object.keys(value).length !== expected.length ||
    !expected.every((key) => Object.hasOwn(value, key))
  ) {
    throw new Error("Invalid update manifest shape");
  }
  return value as Record<string, unknown>;
}

function artifactOf(bytes: Uint8Array, id: string, maxBytes: number): Artifact {
  const value = record(
    bytes,
    ["version", "appId", "platform", "arch", "release", "size", "sha256", "url"],
    true,
  );
  const { release, size, sha256 } = value;
  if (
    (value.version !== 1 && value.version !== 2 && value.version !== 3) ||
    value.appId !== id ||
    value.platform !== process.platform ||
    value.arch !== process.arch ||
    typeof release !== "number" ||
    !Number.isSafeInteger(release) ||
    release < 1 ||
    typeof size !== "number" ||
    !Number.isSafeInteger(size) ||
    size < 1 ||
    size > maxBytes ||
    typeof sha256 !== "string" ||
    !/^[0-9a-f]{64}$/.test(sha256)
  ) {
    throw new Error("Invalid release or incompatible update target");
  }
  const artifact = { release, size, sha256, url: updateUrl(value.url) };
  if (value.version === 1) return artifact;
  if (value.version === 3) {
    if (value.kind !== "bundle" || !validSizes(value.sizes, size, process.platform))
      throw new Error("Invalid whole application update");
    return { ...artifact, sizes: value.sizes };
  }
  const { hostSha256 } = value;
  const kind =
    process.platform === "linux"
      ? "linux-driver"
      : process.platform === "win32"
        ? "windows-driver"
        : undefined;
  if (
    !kind ||
    value.kind !== kind ||
    typeof hostSha256 !== "string" ||
    !/^[0-9a-f]{64}$/.test(hostSha256)
  )
    throw new Error("Invalid driver update");
  return { ...artifact, hostSha256 };
}

/** Enforce the limit on the stream even if Content-Length is absent or false. */
async function readUpdate(
  download: Download,
  url: string,
  limit: number,
  timeout: number,
  consume: (bytes: Uint8Array) => void | Promise<void>,
): Promise<number> {
  const response = await download(url, {
    credentials: "omit",
    redirect: "error",
    decompress: false,
    headers: { "accept-encoding": "identity" },
    signal: AbortSignal.timeout(timeout),
  });
  if (!response.body) throw new Error("Empty update response");
  const reader = response.body.getReader();
  let count = 0;
  try {
    const length = response.headers.get("content-length");
    const encoding = response.headers.get("content-encoding");
    if (
      response.redirected ||
      response.status !== 200 ||
      (encoding !== null && encoding !== "identity") ||
      (length !== null && (!/^\d+$/.test(length) || Number(length) > limit))
    ) {
      throw new Error("Unexpected update response");
    }
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      count += value.byteLength;
      if (count > limit) throw new Error("Update exceeds size limit");
      await consume(value);
    }
    if (length !== null && count !== Number(length)) throw new Error("Incomplete update");
    return count;
  } finally {
    await reader.cancel().catch(() => {});
  }
}

async function stage(download: Download, cache: string, artifact: Artifact): Promise<string> {
  const directory = privateDirectory(cache, "updates");
  const path = join(directory, `release-${artifact.release}-${crypto.randomUUID()}.bin`);
  const partial = `${path}.part`;
  const digest = new Bun.CryptoHasher("sha256");
  const file = await open(partial, "wx", 0o600);
  try {
    try {
      const size = await readUpdate(
        download,
        artifact.url,
        artifact.size,
        120_000,
        async (bytes) => {
          digest.update(bytes);
          let offset = 0;
          while (offset < bytes.byteLength) {
            const { bytesWritten } = await file.write(bytes.subarray(offset));
            if (!bytesWritten) throw new Error("Failed to write update");
            offset += bytesWritten;
          }
        },
      );
      if (size !== artifact.size || digest.digest("hex") !== artifact.sha256) {
        throw new Error("Update verification failed");
      }
      await file.sync();
    } finally {
      await file.close();
    }
    await rename(partial, path);
    return path;
  } catch (error) {
    await rm(partial, { force: true });
    throw error;
  }
}

/** Verify the exact decoded bytes before parsing any artifact fields. */
export async function checkPinnedUpdate(
  { appId, currentRelease, manifestUrl, publicKey, maxBytes = 256 * MIB }: UpdateOptions,
  cache: string,
  download: Download,
): Promise<UpdateCandidate | null> {
  if (!Number.isSafeInteger(currentRelease) || currentRelease < 0) {
    throw new Error("Expected an installed release number");
  }
  if (!Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > 2048 * MIB) {
    throw new Error("Invalid update size limit");
  }
  const key = await crypto.subtle.importKey("raw", decodeBase64(publicKey, 32), "Ed25519", false, [
    "verify",
  ]);
  const manifest = new Uint8Array(MANIFEST_LIMIT);
  let offset = 0;
  await readUpdate(download, updateUrl(manifestUrl), MANIFEST_LIMIT, 15_000, (bytes) => {
    manifest.set(bytes, offset);
    offset += bytes.byteLength;
  });
  const envelope = record(manifest.subarray(0, offset), ["payload", "signature"]);
  const payload = decodeBase64(envelope.payload);
  const signature = decodeBase64(envelope.signature, 64);
  if (!(await crypto.subtle.verify("Ed25519", key, signature, payload))) {
    throw new Error("Invalid update signature");
  }
  const artifact = artifactOf(payload, appId, maxBytes);
  if (artifact.release <= currentRelease) return null;
  let pending: Promise<string> | undefined;
  const downloadOnce = (): Promise<string> => {
    pending ??= stage(download, cache, artifact).catch((error: unknown) => {
      pending = undefined;
      throw error;
    });
    return pending;
  };
  const installAndRestart = artifact.sizes
    ? bundleInstaller(appId, { ...artifact, sizes: artifact.sizes }, downloadOnce)
    : process.platform === "win32"
      ? windowsInstaller(appId, artifact, downloadOnce)
      : driverInstaller(appId, artifact, downloadOnce);
  return {
    release: artifact.release,
    size: artifact.size,
    sha256: artifact.sha256,
    stage: downloadOnce,
    ...(installAndRestart ? { installAndRestart } : {}),
  };
}
