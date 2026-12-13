import type { Database } from "bun:sqlite";
import { lstatSync, mkdirSync, unlinkSync } from "node:fs";
import { validateAppId } from "./lib/app-directories.ts";

/** Untrusted input from a second launch by the same OS user. */
export interface SecondLaunch {
  args: string[];
  cwd: string;
}

export interface InstanceLock {
  /** Stop accepting launches and allow another process to become the owner. */
  release(): Promise<void>;
}

type Receiver = (launch: SecondLaunch) => void | Promise<void>;
const MAX_BYTES = 64 * 1024;
const ROUTE = "/v1/launch";

/** A short, owner-only directory keeps the socket within sockaddr_un limits. */
function runtimeDirectory(appId: string): string {
  validateAppId(appId);
  const uid = process.geteuid?.();
  if (uid === undefined || (process.platform !== "darwin" && process.platform !== "linux")) {
    throw new Error("Single-instance delivery requires macOS or Linux");
  }
  const key = new Bun.CryptoHasher("sha256").update(appId).digest("hex").slice(0, 32);
  const directory = `/tmp/mirin-${uid}-${key}`;
  mkdirSync(directory, { mode: 0o700, recursive: true });
  const info = lstatSync(directory);
  if (!info.isDirectory() || info.uid !== uid || (info.mode & 0o077) !== 0) {
    throw new Error("Expected a private user-owned instance directory");
  }
  return directory;
}

function parseLaunch(value: unknown): SecondLaunch | null {
  if (typeof value !== "object" || value === null || !("cwd" in value) || !("args" in value)) {
    return null;
  }
  const { args, cwd } = value;
  if (
    typeof cwd !== "string" ||
    !cwd.startsWith("/") ||
    cwd.includes("\0") ||
    !Array.isArray(args) ||
    !args.every((a: unknown): a is string => typeof a === "string" && !a.includes("\0"))
  ) {
    return null;
  }
  return { cwd, args };
}

/** The OS releases SQLite's write lock on process exit, including SIGKILL.
 * Never remove its file. A new inode would give a new process a second lock. */
async function claim(path: string): Promise<Database | null> {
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

function listen(db: Database, socket: string, receive: Receiver): InstanceLock {
  // Only the current owner may remove an abandoned endpoint after a crash.
  const info = lstatSync(socket, { throwIfNoEntry: false });
  if (info) {
    if (!info.isSocket()) throw new Error("Invalid instance socket");
    unlinkSync(socket);
  }
  const server = Bun.serve({
    unix: socket,
    development: false,
    maxRequestBodySize: MAX_BYTES,
    async fetch(request) {
      // The listener retains the database even when the caller drops its handle.
      if (!db.inTransaction) return new Response(null, { status: 503 });
      if (request.method !== "POST" || new URL(request.url).pathname !== ROUTE) {
        return new Response(null, { status: 404 });
      }
      const launch = parseLaunch(await request.json().catch(() => null));
      if (!launch) return new Response(null, { status: 400 });
      try {
        await receive(launch);
        return new Response(null, { status: 204 });
      } catch {
        return new Response(null, { status: 500 });
      }
    },
  });
  let releasing: Promise<void> | undefined;
  return {
    release() {
      releasing ??= server.stop(true).finally(() => db.close());
      return releasing;
    },
  };
}

/**
 * Become the primary instance for this user and app id, or return null after
 * the primary acknowledges this launch. Failed delivery rejects. A timeout
 * cannot prove the callback did not run, so never replay a submitted request.
 * The owner should release its lock on shutdown.
 */
export async function requestSingleInstance(
  appId: string,
  onLaunch: Receiver,
  args: readonly string[] = Bun.argv.slice(2),
): Promise<InstanceLock | null> {
  const directory = runtimeDirectory(appId);
  const socket = `${directory}/launch.sock`;
  const launch = parseLaunch({ args, cwd: process.cwd() });
  if (!launch) throw new Error("Invalid launch arguments");
  const body = JSON.stringify(launch);
  if (new TextEncoder().encode(body).length > MAX_BYTES) throw new Error("Launch exceeds 64 KiB");

  const deadline = performance.now() + 1500;
  for (;;) {
    const db = await claim(`${directory}/owner.db`);
    if (db) {
      try {
        return listen(db, socket, onLaunch);
      } catch (error) {
        db.close();
        throw error;
      }
    }
    try {
      const response = await fetch(`http://localhost${ROUTE}`, {
        unix: socket,
        method: "POST",
        body,
        signal: AbortSignal.timeout(5000),
        keepalive: false,
        redirect: "error",
      });
      if (response.status !== 204) throw new Error("Primary instance declined launch");
      return null;
    } catch (error) {
      // Another process can own the lock just before it creates its socket.
      if (
        !(error instanceof Error) ||
        !("code" in error) ||
        !["FailedToOpenSocket", "ECONNREFUSED", "ENOENT"].includes(String(error.code)) ||
        performance.now() >= deadline
      ) {
        throw error;
      }
      await Bun.sleep(20);
    }
  }
}
