/** On Windows, keep launch traffic in the current user's local profile.
 * Ownership and the mailbox have separate databases. Holding the owner write
 * lock for the life of the process must not block incoming launches. */
import type { Database } from "bun:sqlite";
import { lstatSync, mkdirSync, watch } from "node:fs";
import { userInfo } from "node:os";
import { dirname, join, win32 } from "node:path";
import type { InstanceLock } from "../single-instance.ts";
import { claim, instanceKey, MAX_BYTES, parseLaunch, type Receiver } from "./instance-launch.ts";

export function windowsInstancePath(appId: string): string {
  const home = userInfo().homedir;
  if (!/^[a-z]:[\\/]/i.test(home)) throw new Error("Expected a local Windows profile");
  return win32.join(home, "AppData", "Local", `mirin-instance-${instanceKey(appId)}`);
}

async function mailbox(path: string): Promise<Database> {
  const { Database } = await import("bun:sqlite");
  const info = lstatSync(path, { throwIfNoEntry: false });
  if (info && !info.isFile()) throw new Error("Invalid instance mailbox");
  const db = new Database(path);
  try {
    db.exec(`PRAGMA busy_timeout=1500;
      PRAGMA trusted_schema=OFF;
      PRAGMA secure_delete=ON;
      CREATE TABLE IF NOT EXISTS launches (
        id TEXT PRIMARY KEY, expires INTEGER NOT NULL,
        body TEXT CHECK(length(CAST(body AS BLOB)) <= ${MAX_BYTES}), accepted INTEGER
      )`);
    db.run("DELETE FROM launches WHERE expires <= ?", [Date.now()]);
    return db;
  } catch (error) {
    db.close();
    throw error;
  }
}

async function post(db: Database, body: string): Promise<void> {
  const id = crypto.randomUUID();
  const deadline = performance.now() + 5000;
  const receipt = db.query<{ accepted: number | null }, [string]>(
    "SELECT accepted FROM launches WHERE id = ?",
  );
  db.run("INSERT INTO launches(id, expires, body) VALUES (?, ?, ?)", [id, Date.now() + 5000, body]);
  try {
    while (performance.now() < deadline) {
      await Bun.sleep(20);
      const row = receipt.get(id);
      if (row?.accepted === 1) return;
      if (row?.accepted !== null) throw new Error("Primary instance declined launch");
    }
    throw new Error("Timed out waiting for launch acknowledgement");
  } finally {
    db.run("DELETE FROM launches WHERE id = ?", [id]);
  }
}

function listen(path: string, db: Database, owner: Database, receive: Receiver): InstanceLock {
  // The primary also drives the UI. Keep lock waits short here and retry
  // contention asynchronously. Secondaries have a longer startup allowance.
  db.exec("PRAGMA busy_timeout=15");
  let closed = false;
  let running = 0;
  const pending = db.query<{ id: string; body: unknown }, [number, number]>(
    `SELECT id, CASE WHEN length(CAST(body AS BLOB)) <= ${MAX_BYTES} THEN body END AS body
     FROM launches WHERE body IS NOT NULL AND expires > ? ORDER BY rowid LIMIT ?`,
  );
  // Erase the arguments before invoking user code. A process crash during
  // the callback must never replay that launch on the next app startup.
  const take = db.query(
    "UPDATE launches SET body = NULL WHERE id = ? AND body IS NOT NULL AND expires > ?",
  );
  const confirm = db.query("UPDATE launches SET accepted = ? WHERE id = ? AND body IS NULL");

  async function deliver(id: string, body: unknown): Promise<void> {
    let accepted = false;
    try {
      const launch = typeof body === "string" && parseLaunch(JSON.parse(body), true);
      if (launch) {
        await receive(launch);
        accepted = true;
      }
    } catch {
      // Invalid messages and rejected callbacks share the same negative receipt.
    }
    const deadline = performance.now() + 1500;
    while (!closed) {
      try {
        confirm.run(Number(accepted), id);
        return;
      } catch (error) {
        if (
          !(error instanceof Error) ||
          !("code" in error) ||
          error.code !== "SQLITE_BUSY" ||
          performance.now() >= deadline
        )
          throw error;
        await Bun.sleep(10);
      }
    }
  }

  function drain(): void {
    // Keep the lock alive even if an app drops its handle.
    if (closed || !owner.inTransaction || running >= 8) return;
    try {
      for (const { id, body } of pending.all(Date.now(), 8 - running)) {
        if (closed) return;
        if (!take.run(id, Date.now()).changes) continue;
        running++;
        void deliver(id, body)
          .catch(() => {})
          .finally(() => {
            running--;
            drain();
          });
      }
    } catch {
      // The next wake retries pending rows after SQLite contention. A failed
      // acknowledgement times out at the sender and is never replayed.
    }
  }

  // File events avoid a tight polling loop. A slow fallback also handles
  // coalesced notifications or writes observed just before a commit.
  let pendingWake: ReturnType<typeof setTimeout> | undefined;
  const watcher = watch(dirname(path), () => {
    if (closed || pendingWake) return;
    pendingWake = setTimeout(() => {
      pendingWake = undefined;
      drain();
    }, 5);
  });
  watcher.on("error", () => watcher.close());
  const timer = setInterval(drain, 500);
  setImmediate(drain);
  return {
    async release() {
      if (closed) return;
      closed = true;
      clearInterval(timer);
      clearTimeout(pendingWake);
      watcher.close();
      db.close();
      owner.close();
    },
  };
}

export async function requestMailbox(
  directory: string,
  receive: Receiver,
  body: string,
): Promise<InstanceLock | null> {
  mkdirSync(directory, { recursive: true, mode: 0o700 });
  if (!lstatSync(directory).isDirectory()) throw new Error("Invalid instance directory");
  const path = join(directory, "mailbox.db");
  const owner = await claim(join(directory, "owner.db"));
  let db: Database | undefined;
  try {
    db = await mailbox(path);
    if (owner) return listen(path, db, owner, receive);
  } catch (error) {
    db?.close();
    owner?.close();
    throw error;
  }
  try {
    await post(db, body);
    return null;
  } finally {
    db.close();
  }
}
