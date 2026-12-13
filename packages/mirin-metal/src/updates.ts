import { appPaths } from "./app-paths.ts";
import { checkPinnedUpdate } from "./lib/update-check.ts";

export interface UpdateOptions {
  /** Stable identity and monotonic integer baked into this installed build. */
  appId: string;
  currentRelease: number;
  manifestUrl: string;
  /** Pinned raw 32-byte Ed25519 public key in canonical base64. */
  publicKey: string;
  /** Maximum artifact size in bytes. Defaults to 256 MiB, capped at 2 GiB. */
  maxBytes?: number;
}

export interface UpdateCandidate {
  readonly release: number;
  readonly size: number;
  readonly sha256: string;
  /** Download and verify this artifact. Returns a private local filename. */
  stage(): Promise<string>;
  /** Only for a signed Linux driver release in its matching packaged app.
   * Return true from quit once all documents and owned resources are closed.
   * A veto resolves to false. A successful restart replaces this process. */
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
