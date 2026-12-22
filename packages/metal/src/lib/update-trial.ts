/** What this device knows of a release it installed: started and not proven yet, or failed. */
import { readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { privateDirectory } from "./private-directory.ts";
import { isRelease, type Release } from "./update-release.ts";

/** `pid` tells a second copy started during the trial from a start after a crash. */
export type Trial =
  | { state: "started"; release: Release; pid: number }
  | { state: "failed"; release: Release };

const FOLDER = "update-trial";
const FILE = "trial.json";

function parseTrial(text: string): Trial | undefined {
  const value: unknown = JSON.parse(text);
  if (typeof value !== "object" || value === null) return undefined;
  const { state, release, pid } = value as Record<string, unknown>;
  if (!isRelease(release)) return undefined;
  if (state === "failed") return { state, release };
  if (state !== "started" || typeof pid !== "number" || !Number.isSafeInteger(pid) || pid < 1)
    return undefined;
  return { state, release, pid };
}

export function readTrial(cache: string): Trial | undefined {
  try {
    return parseTrial(readFileSync(join(cache, FOLDER, FILE), "utf8"));
  } catch {
    return undefined;
  }
}

export function writeTrial(cache: string, trial: Trial): void {
  const folder = privateDirectory(cache, FOLDER);
  const next = join(folder, `${crypto.randomUUID()}.tmp`);
  writeFileSync(next, JSON.stringify(trial), { flag: "wx", mode: 0o600 });
  renameSync(next, join(folder, FILE));
}

/** Synchronous for the process's exit handler. A failure stays on record. */
export function endTrial(cache: string): void {
  if (readTrial(cache)?.state === "started")
    rmSync(join(cache, FOLDER), { recursive: true, force: true });
}

export function hasFailed(cache: string, release: Release): boolean {
  const trial = readTrial(cache);
  return trial?.state === "failed" && trial.release === release;
}

export function hasDied(trial: Trial): boolean {
  if (trial.state !== "started") return false;
  if (trial.pid === process.pid) return true;
  try {
    process.kill(trial.pid, 0);
    return false;
  } catch {
    return true;
  }
}
