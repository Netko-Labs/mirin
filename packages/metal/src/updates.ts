import { appPaths } from "./app-paths.ts";
import { installedRoot } from "./lib/update-bundle.ts";
import { checkPinnedUpdate } from "./lib/update-check.ts";
import { proveRelease, removePrevious } from "./lib/update-previous.ts";
import { isRelease } from "./lib/update-release.ts";
import { packagedVersion } from "./packaged.ts";

export interface UpdateOptions {
  /** Stable identity baked into this installed build. */
  appId: string;
  /** The installed version, such as "0.2.0", or the increasing number of an
   * app that counts its releases. Any version is newer than any number. */
  currentRelease: number | string;
  /** The signed manifest's address. `githubReleases` names one on GitHub. */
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
  readonly release: number | string;
  readonly size: number;
  readonly sha256: string;
  /** rollBackFailedUpdate has already gone back from this release on this
   * device. It can be tried again, but only offer it when the person asks. */
  readonly hasFailed: boolean;
  /** Download and verify this release. Returns a private local path: the
   * artifact, or a tree release's folder. Calls share one download. */
  stage(onProgress?: (progress: UpdateProgress) => void): Promise<string>;
  /** Only for a supported signed release in its matching packaged app.
   * Return true from quit once all documents and owned resources are closed.
   * A veto resolves to false. A successful restart ends this process. */
  installAndRestart?(quit: () => boolean | Promise<boolean>): Promise<false>;
}

/**
 * The manifest of this platform in a public repository's latest GitHub release.
 * GitHub leaves out drafts and releases marked as a pre-release.
 */
export function githubReleases(repository: string): string {
  const [owner = "", name = "", ...rest] = repository.split("/");
  const isName = (part: string): boolean => /^[\w.-]{1,100}$/.test(part) && !/^\.+$/.test(part);
  if (!isName(owner) || !isName(name) || rest.length > 0)
    throw new Error("Expected a GitHub repository as owner/name");
  return `https://github.com/${owner}/${name}/releases/latest/download/latest-${process.platform}-${process.arch}.json`;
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

/**
 * Go back to the previous application if this release was started before and
 * died: it ended without exit code 0 and before removePreviousVersion. Going
 * back restarts this process into the previous version. Call it on every
 * start, before importing the rest of the app, so a crash there counts too.
 * Rolling back never keeps an app from starting: a failure is only logged.
 * The release defaults to the packaged version. A build without one has no trials.
 */
export async function rollBackFailedUpdate(
  appId: string,
  currentRelease: number | string | undefined = packagedVersion(),
): Promise<void> {
  if (currentRelease === undefined) return;
  if (!isRelease(currentRelease))
    throw new Error("Expected an installed version or release number");
  const { cache } = appPaths(appId);
  const root = installedRoot(appId);
  if (!root) return;
  try {
    await proveRelease(root, cache, appId, currentRelease);
  } catch (error) {
    console.error("[mirin-metal] could not go back to the previous version:", error);
  }
}
