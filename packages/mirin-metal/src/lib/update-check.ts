import { open, rename, rm } from "node:fs/promises";
import { join } from "node:path";

import type { UpdateCandidate, UpdateOptions } from "../updates.ts";
import { privateDirectory } from "./private-directory.ts";

type Download = (url: string, options: RequestInit & { decompress: false }) => Promise<Response>;
type Artifact = Omit<UpdateCandidate, "stage"> & { url: string };

const MANIFEST_LIMIT = 16 * 1024;
const MIB = 1024 * 1024;

function https(value: unknown): string {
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

function record(bytes: Uint8Array, keys: string[]): Record<string, unknown> {
  const value: unknown = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  if (
    typeof value !== "object" ||
    value === null ||
    Array.isArray(value) ||
    Object.keys(value).length !== keys.length ||
    !keys.every((key) => Object.hasOwn(value, key))
  ) {
    throw new Error("Invalid update manifest shape");
  }
  return value as Record<string, unknown>;
}

function artifactOf(bytes: Uint8Array, id: string, maxBytes: number): Artifact {
  const value = record(bytes, [
    "version",
    "appId",
    "platform",
    "arch",
    "release",
    "size",
    "sha256",
    "url",
  ]);
  const { release, size, sha256 } = value;
  if (
    value.version !== 1 ||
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
  return { release, size, sha256, url: https(value.url) };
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
  await readUpdate(download, https(manifestUrl), MANIFEST_LIMIT, 15_000, (bytes) => {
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
  return {
    release: artifact.release,
    size: artifact.size,
    sha256: artifact.sha256,
    stage() {
      pending ??= stage(download, cache, artifact).catch((error: unknown) => {
        pending = undefined;
        throw error;
      });
      return pending;
    },
  };
}
