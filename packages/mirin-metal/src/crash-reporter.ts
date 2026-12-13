import { readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { appPaths } from "./app-paths.ts";
import { privateDirectory } from "./lib/private-directory.ts";
import { isHostVersion } from "./lib/protocol.ts";
import { requestedClose } from "./lib/requested-close.ts";
import type { HostExit, NativeHostTransport } from "./types.ts";

export interface CrashReporterOptions {
  appId: string;
  /** A release identifier such as 1.0.0-beta.3. Never include user info here. */
  appVersion: string;
  /** Number of recent reports to retain for this app. Defaults to 10, maximum 100. */
  maxReports?: number;
}

const REPORT = /^host-\d{13}-[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\.json$/;

function trimReports(directory: string, keep: number): void {
  const names = readdirSync(directory, { withFileTypes: true })
    .filter((entry) => entry.isFile() && REPORT.test(entry.name))
    .map((entry) => entry.name)
    .sort();
  for (const name of names.slice(0, -keep)) rmSync(join(directory, name), { force: true });
}

/**
 * Record only unexpected native host exits. Resolve to the local filename,
 * or null after a clean exit or host.close(). No content or network access.
 */
export async function attachCrashReporter(
  host: NativeHostTransport,
  { appId, appVersion, maxReports = 10 }: CrashReporterOptions,
): Promise<string | null> {
  const { data } = appPaths(appId);
  if (typeof appVersion !== "string" || !/^[a-z0-9][a-z0-9.+_-]{0,63}$/i.test(appVersion)) {
    throw new Error("Invalid crash report version");
  }
  if (!Number.isInteger(maxReports) || maxReports < 1 || maxReports > 100) {
    throw new Error("Expected maxReports between 1 and 100");
  }

  let hostVersion: string | null = null;
  const announced = new Promise<void>((resolve) => {
    host.onEvent((event) => {
      if (event.type !== "protocol") return;
      if (isHostVersion(event.hostVersion)) hostVersion = event.hostVersion;
      resolve();
    });
  });
  const { code, signal } = await new Promise<HostExit>((resolve) => host.onExit(resolve));
  if (requestedClose(host) || (signal === null && code === 0)) return null;
  const bySignal =
    code === null && typeof signal === "string" && /^SIG[A-Z0-9]{1,16}$/.test(signal);
  const byCode = signal === null && Number.isSafeInteger(code) && code !== null && code !== 0;
  if (!bySignal && !byCode) throw new Error("Invalid native host exit");

  // An early failure can close the process before Bun drains its first
  // stdout line. Older hosts and startup failures may never announce.
  if (!hostVersion) await Promise.race([announced, Bun.sleep(100)]);
  const directory = privateDirectory(data, "crash-reports");
  const now = new Date();
  const record = {
    appId,
    appVersion,
    hostVersion,
    time: now.toISOString(),
    platform: process.platform,
    arch: process.arch,
    code,
    signal,
  };
  const filename = `host-${now.getTime()}-${Bun.randomUUIDv7()}.json`;
  const path = join(directory, filename);
  writeFileSync(path, `${JSON.stringify(record)}\n`, { flag: "wx", mode: 0o600 });
  trimReports(directory, maxReports);
  return path;
}
