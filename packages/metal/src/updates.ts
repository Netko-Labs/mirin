import { appPaths } from "./app-paths.ts";
import { installedRoot, removePrevious } from "./lib/update-bundle.ts";
import { checkPinnedUpdate } from "./lib/update-check.ts";

export interface UpdateOptions {
  /** Stable identity and monotonic integer baked into this installed build. */
  appId: string;
  currentRelease: number;
  manifestUrl: string;
  /** Pinned raw 32-byte Ed25519 public key in canonical base64. */
  publicKey: string;
  /** Maximum size in bytes of the artifact, or of the whole application for a
   * tree release. Defaults to 256 MiB, capped at 2 GiB. */
  maxBytes?: number;
}

/** Bytes of this download. A tree release leaves out the content already installed. */
export interface UpdateProgress {
  received: number;
  total: number;
}

export interface UpdateCandidate {
  readonly release: number;
  readonly size: number;
  readonly sha256: string;
  /** Download and verify this release. Returns a private local path: the
   * artifact, or a tree release's folder. Calls share one download. */
  stage(onProgress?: (progress: UpdateProgress) => void): Promise<string>;
  /** Only for a supported signed release in its matching packaged app.
   * Return true from quit once all documents and owned resources are closed.
   * A veto resolves to false. A successful restart ends this process. */
  installAndRestart?(quit: () => boolean | Promise<boolean>): Promise<false>;
}

/**
 * Verify a signed manifest for this app and platform. Resolve to null for
 * an older or equal release. Calling stage or installAndRestart separately
 * starts the download. General-purpose artifacts only support staging.
 */
export async function checkForUpdate(options: UpdateOptions): Promise<UpdateCandidate | null> {
  const { cache } = appPaths(options.appId);
  return checkPinnedUpdate(options, cache, (url, init) => fetch(url, init));
}

/**
 * Delete the application that the last update replaced, and its downloads.
 * Call it once the new version has proved it works: the next installation is
 * refused while the previous one is kept. Resolves to false when there is none.
 */
export async function removePreviousVersion(appId: string): Promise<boolean> {
  const { cache } = appPaths(appId);
  const root = installedRoot(appId);
  return root ? removePrevious(root, cache) : false;
}
