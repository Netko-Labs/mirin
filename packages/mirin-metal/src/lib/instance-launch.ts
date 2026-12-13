import type { Database } from "bun:sqlite";
import { lstatSync } from "node:fs";
import type { SecondLaunch } from "../single-instance.ts";
import { validateAppId } from "./app-directories.ts";

export type Receiver = (launch: SecondLaunch) => void | Promise<void>;
export const MAX_BYTES = 64 * 1024;

export function instanceKey(appId: string): string {
  validateAppId(appId);
  return new Bun.CryptoHasher("sha256").update(appId).digest("hex").slice(0, 32);
}

export function parseLaunch(value: unknown, windows: boolean): SecondLaunch | null {
  if (typeof value !== "object" || value === null || !("cwd" in value) || !("args" in value)) {
    return null;
  }
  const { args, cwd } = value;
  if (
    typeof cwd !== "string" ||
    !(windows ? /^[a-z]:[\\/]/i.test(cwd) : cwd.startsWith("/")) ||
    cwd.includes("\0") ||
    !Array.isArray(args) ||
    !args.every((a: unknown): a is string => typeof a === "string" && !a.includes("\0"))
  ) {
    return null;
  }
  return { cwd, args };
}

export function encodeLaunch(args: readonly string[], cwd: string, windows: boolean): string {
  const launch = parseLaunch({ args, cwd }, windows);
  if (!launch) throw new Error("Invalid launch arguments");
  const body = JSON.stringify(launch);
  if (new TextEncoder().encode(body).length > MAX_BYTES) throw new Error("Launch exceeds 64 KiB");
  return body;
}

/** The OS releases SQLite's write lock on process exit, including SIGKILL.
 * Never remove its file. A new inode would give a new process a second lock. */
export async function claim(path: string): Promise<Database | null> {
  const { Database, SQLiteError } = await import("bun:sqlite");
  const info = lstatSync(path, { throwIfNoEntry: false });
  if (info && !info.isFile()) throw new Error("Invalid instance lock file");
  const db = new Database(path);
  try {
    db.exec("BEGIN IMMEDIATE");
    return db;
  } catch (error) {
    db.close();
    if (error instanceof SQLiteError && error.code === "SQLITE_BUSY") return null;
    throw error;
  }
}
