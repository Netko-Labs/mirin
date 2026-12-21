import type { Database } from "bun:sqlite";
import { lstatSync, mkdirSync, unlinkSync } from "node:fs";
import {
  claim,
  encodeLaunch,
  instanceKey,
  MAX_BYTES,
  parseLaunch,
  type Receiver,
} from "./lib/instance-launch.ts";
import { requestMailbox, windowsInstancePath } from "./lib/instance-mailbox.ts";
import { packagedOpenEvents } from "./lib/macos-open.ts";

/** Untrusted input from a second launch by the same OS user. */
export interface SecondLaunch {
  args: string[];
  cwd: string;
}

export interface InstanceLock {
  /** Stop accepting launches and allow another process to become the owner. */
  release(): Promise<void>;
}

const ROUTE = "/v1/launch";

/** A short, owner-only directory keeps the socket within sockaddr_un limits. */
function runtimeDirectory(appId: string): string {
  const uid = process.geteuid?.();
  if (uid === undefined || (process.platform !== "darwin" && process.platform !== "linux")) {
    throw new Error("Single-instance delivery requires macOS, Linux or Windows");
  }
  const directory = `/tmp/mirin-${uid}-${instanceKey(appId)}`;
  mkdirSync(directory, { mode: 0o700, recursive: true });
  const info = lstatSync(directory);
  if (!info.isDirectory() || info.uid !== uid || (info.mode & 0o077) !== 0) {
    throw new Error("Expected a private user-owned instance directory");
  }
  return directory;
}

function listen(
  db: Database,
  socket: string,
  receive: Receiver,
  stopEvents?: () => void,
): InstanceLock {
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
      const launch = parseLaunch(await request.json().catch(() => null), false);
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
      if (!releasing) {
        stopEvents?.();
        releasing = server.stop(true).finally(() => db.close());
      }
      return releasing;
    },
  };
}

/**
 * Become the primary instance for this user and app id, or return null after
 * the primary acknowledges this launch. Failed delivery rejects. A timeout
 * cannot prove the callback did not run, so never replay a submitted request.
 * Windows uses a SQLite mailbox in the local user profile, with launch
 * arguments briefly on disk. Avoid passing secrets on the command line.
 * The owner should release its lock on shutdown.
 */
export async function requestSingleInstance(
  appId: string,
  onLaunch: Receiver,
  args: readonly string[] = Bun.argv.slice(2),
): Promise<InstanceLock | null> {
  const body = encodeLaunch(args, process.cwd(), process.platform === "win32");
  if (process.platform === "win32")
    return requestMailbox(windowsInstancePath(appId), onLaunch, body);
  const directory = runtimeDirectory(appId);
  const socket = `${directory}/launch.sock`;
  const deadline = performance.now() + 1500;
  for (;;) {
    const db = await claim(`${directory}/owner.db`);
    if (db) {
      let stopEvents: (() => void) | undefined;
      try {
        stopEvents = packagedOpenEvents(appId, onLaunch);
        return listen(db, socket, onLaunch, stopEvents);
      } catch (error) {
        stopEvents?.();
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
