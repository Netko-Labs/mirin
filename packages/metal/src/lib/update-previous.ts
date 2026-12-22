/** The application that an update replaced waits beside the new one until that proves it works. */
import { lstat, readdir, rm } from "node:fs/promises";
import { basename, join } from "node:path";
import { privateDirectory } from "./private-directory.ts";
import { checkLocation, directory } from "./update-bundle.ts";
import { inspectLayout } from "./update-layout.ts";
import { isNewer, type Release } from "./update-release.ts";
import { macIdentity } from "./update-signature.ts";
import { directoryExchange } from "./update-swap.ts";
import { endTrial, hasDied, readTrial, writeTrial } from "./update-trial.ts";

async function previousOf(root: string): Promise<string | undefined> {
  const backup = `${root}.previous`;
  if (!(await lstat(backup).catch(() => undefined))) return undefined;
  await directory(backup);
  const held = await readdir(backup);
  if (held.length !== 1 || held[0] !== basename(root))
    throw new Error("Expected only the previous application in the backup directory");
  return join(backup, basename(root));
}

/** Remove what the last update left: the previous application and its downloads. */
export async function removePrevious(root: string, cache: string): Promise<boolean> {
  if (!(await previousOf(root))) return false;
  endTrial(cache);
  await rm(`${root}.previous`, { recursive: true, force: true });
  await rm(privateDirectory(cache, "updates"), { recursive: true, force: true });
  return true;
}

export interface Rollback {
  verify(previous: string): Promise<void>;
  restart(): never;
}

/** Start this release's trial, or go back if its last start ended in a crash. */
export async function tryRelease(
  root: string,
  cache: string,
  release: Release,
  { verify, restart }: Rollback,
): Promise<void> {
  const previous = await previousOf(root);
  // Nothing may wait between this read and the claim below: another copy could take it.
  const trial = readTrial(cache);
  const died = trial !== undefined && hasDied(trial);
  if (trial && isNewer(trial.release, release)) {
    if (died) writeTrial(cache, { state: "failed", release: trial.release });
    return;
  }
  if (!previous) return;
  const isRepeated = trial?.state === "started" && trial.release === release;
  if (isRepeated && !died) return;
  // Claimed before any check, so another copy started now leaves the bundle alone.
  writeTrial(cache, { state: "started", release, pid: process.pid });
  process.on("exit", (code) => {
    if (code === 0) endTrial(cache);
  });
  if (!isRepeated) return;
  await directory(previous);
  await verify(previous);
  const exchange = await directoryExchange(root, previous);
  try {
    // On record first: if the swap is cut short, the next start is a new trial.
    writeTrial(cache, { state: "failed", release });
    exchange.swap();
    try {
      restart();
    } catch (error) {
      exchange.swap();
      throw error;
    }
  } finally {
    exchange.close();
  }
}

async function checkPrevious(root: string, previous: string, id: string): Promise<void> {
  if (process.platform !== "darwin") return inspectLayout(previous, id);
  const [installed, replaced] = await Promise.all([
    macIdentity(root, id),
    macIdentity(previous, id),
  ]);
  if (installed !== replaced) throw new Error("Application signing identity changed");
}

export async function proveRelease(
  root: string,
  cache: string,
  id: string,
  release: Release,
): Promise<void> {
  const exec = process.execve;
  if (!exec) return;
  await tryRelease(root, cache, release, {
    async verify(previous) {
      await checkLocation(root);
      await checkPrevious(root, previous, id);
    },
    restart: () =>
      exec.call(
        process,
        process.execPath,
        [process.execPath, ...process.argv.slice(2)],
        process.env,
      ),
  });
}
