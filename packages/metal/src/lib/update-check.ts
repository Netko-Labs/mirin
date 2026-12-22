import { join } from "node:path";

import type { UpdateCandidate, UpdateOptions, UpdateProgress } from "../updates.ts";
import { privateDirectory } from "./private-directory.ts";
import { bundleInstaller, layoutContents } from "./update-bundle.ts";
import {
  type Download,
  downloadTo,
  type Remote,
  readUpdate,
  updateUrl,
} from "./update-download.ts";
import { validSizes } from "./update-layout.ts";
import { driverInstaller } from "./update-linux.ts";
import { isNewer, isNumbered, isRelease, isVersion, type Release } from "./update-release.ts";
import { INDEX_LIMIT } from "./update-tree.ts";
import { treeRelease } from "./update-tree-stage.ts";
import { hasFailed } from "./update-trial.ts";
import { windowsInstaller } from "./update-windows.ts";

interface Artifact extends Remote {
  release: Release;
  hostSha256?: string;
  sizes?: number[];
  tree?: true;
}
type Report = (received: number, total: number) => void;

const MANIFEST_LIMIT = 16 * 1024;
const MIB = 1024 * 1024;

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
        : version === 4 || version === 5
          ? [...keys, "kind"]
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
    typeof value.version !== "number" ||
    ![1, 2, 3, 4, 5].includes(value.version) ||
    value.appId !== id ||
    value.platform !== process.platform ||
    value.arch !== process.arch ||
    !(value.version === 5 ? isVersion(release) : isNumbered(release) && release > 0) ||
    !isRelease(release) ||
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
  if (value.version === 4) {
    if (value.kind !== "tree" || process.platform !== "darwin" || size > INDEX_LIMIT)
      throw new Error("Invalid application tree update");
    return { ...artifact, tree: true };
  }
  if (value.version === 5) {
    if (value.kind !== "pack" || process.platform !== "darwin" || size > INDEX_LIMIT)
      throw new Error("Invalid application pack update");
    return { ...artifact, offset: 0, tree: true };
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

async function stage(
  download: Download,
  cache: string,
  artifact: Artifact,
  report: Report,
): Promise<string> {
  const directory = privateDirectory(cache, "updates");
  const path = join(directory, `release-${artifact.release}-${crypto.randomUUID()}.bin`);
  let received = 0;
  await downloadTo(download, artifact, path, (bytes) => {
    received += bytes;
    report(received, artifact.size);
  });
  return path;
}

/** Verify the exact decoded bytes before parsing any artifact fields. */
export async function checkPinnedUpdate(
  { appId, currentRelease, manifestUrl, publicKey, maxBytes = 256 * MIB }: UpdateOptions,
  cache: string,
  download: Download,
): Promise<UpdateCandidate | null> {
  if (!isRelease(currentRelease))
    throw new Error("Expected an installed version or release number");
  if (!Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > 2048 * MIB) {
    throw new Error("Invalid update size limit");
  }
  const key = await crypto.subtle.importKey("raw", decodeBase64(publicKey, 32), "Ed25519", false, [
    "verify",
  ]);
  const manifest = new Uint8Array(MANIFEST_LIMIT);
  let offset = 0;
  const limits = { size: MANIFEST_LIMIT, timeout: 15_000 };
  await readUpdate(download, { url: updateUrl(manifestUrl) }, limits, (bytes) => {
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
  if (!isNewer(artifact.release, currentRelease)) return null;
  const tree = artifact.tree && treeRelease(appId, download, cache, artifact, maxBytes);
  const listeners = new Set<(progress: UpdateProgress) => void>();
  const report: Report = (received, total) => {
    for (const listener of listeners) listener({ received, total });
  };
  let pending: Promise<string> | undefined;
  const downloadOnce = (onProgress?: (progress: UpdateProgress) => void): Promise<string> => {
    if (onProgress) listeners.add(onProgress);
    pending ??= (tree ? tree.stage(report) : stage(download, cache, artifact, report)).catch(
      (error: unknown) => {
        pending = undefined;
        throw error;
      },
    );
    return pending;
  };
  const contents =
    tree || (artifact.sizes && layoutContents(appId, { ...artifact, sizes: artifact.sizes }));
  const installAndRestart = contents
    ? bundleInstaller(appId, contents, downloadOnce)
    : process.platform === "win32"
      ? windowsInstaller(appId, artifact, downloadOnce)
      : driverInstaller(appId, artifact, downloadOnce);
  return {
    release: artifact.release,
    size: artifact.size,
    sha256: artifact.sha256,
    hasFailed: hasFailed(cache, artifact.release),
    stage: downloadOnce,
    ...(installAndRestart ? { installAndRestart } : {}),
  };
}
