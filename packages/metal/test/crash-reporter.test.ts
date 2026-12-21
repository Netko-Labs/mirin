import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { attachCrashReporter, type CrashReporterOptions } from "../src/crash-reporter.ts";
import { spawnNativeHost } from "../src/host.ts";
import { resolveAppPaths } from "../src/lib/app-directories.ts";

const appId = "test.mirin.crash";
const appVersion = "2.1.0-alpha.1";
let home: string;
let binaryPath: string;
let reports: string;

beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), "mirin-crash-"));
  binaryPath = join(home, "host");
  writeFileSync(
    binaryPath,
    '#!/bin/sh\ncase "$MODE" in\n  clean) exit 0;;\n  close) read -r line;;\n  signal) kill -TERM $$;;\n  *) echo "private data" >&2; exit 42;;\nesac\n',
    { mode: 0o755 },
  );
  const { data } = resolveAppPaths(appId, process.platform, { HOME: home, XDG_DATA_HOME: home });
  reports = join(data, "crash-reports");
});

afterEach(() => rmSync(home, { recursive: true, force: true }));

/** Isolate the application's data directory from the developer and other tests. */
async function run(mode: "clean" | "close" | "signal" | "failure"): Promise<string> {
  const source = [
    `import { spawnNativeHost } from ${JSON.stringify(import.meta.resolve("../src/host.ts"))}`,
    `import { attachCrashReporter } from ${JSON.stringify(import.meta.resolve("../src/crash-reporter.ts"))}`,
    "const host = spawnNativeHost(process.env.TEST_HOST, { onStderr() {} })",
    "const result = attachCrashReporter(host, JSON.parse(process.env.OPTIONS))",
    'if (process.env.MODE === "close") host.close()',
    'console.log((await result) ?? "skipped")',
  ].join(";\n");
  const options: CrashReporterOptions = { appId, appVersion, maxReports: 2 };
  const child = Bun.spawn([process.execPath, "-e", source], {
    env: {
      ...process.env,
      HOME: home,
      XDG_DATA_HOME: home,
      MODE: mode,
      TEST_HOST:
        mode === "failure" ? join(import.meta.dir, "fixtures", "diagnostic-host.ts") : binaryPath,
      OPTIONS: JSON.stringify(options),
    },
    stdout: "pipe",
    stderr: "pipe",
  });
  const [exit, output, error] = await Promise.all([
    child.exited,
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
  ]);
  if (exit !== 0) throw new Error(error);
  return output.trim();
}

test("successful and explicitly closed hosts write nothing", async () => {
  expect(await run("clean")).toBe("skipped");
  expect(await run("close")).toBe("skipped");
  expect(existsSync(reports)).toBe(false);
});

test("abnormal exits save bounded, private metadata and preserve other files", async () => {
  const first = await run("failure");
  expect(dirname(first)).toBe(reports);
  expect(statSync(reports).mode & 0o777).toBe(0o700);
  expect(statSync(first).mode & 0o777).toBe(0o600);
  expect(await Bun.file(first).json()).toEqual({
    appId,
    appVersion,
    hostVersion: "0.4.9-alpha.2",
    arch: process.arch,
    platform: process.platform,
    time: expect.stringMatching(/^\d{4}-.*Z$/),
    code: 42,
    signal: null,
  });
  writeFileSync(join(reports, "keep.json"), "unrelated");
  const second = await run("signal");
  expect(await Bun.file(second).json()).toMatchObject({
    code: null,
    signal: "SIGTERM",
    hostVersion: null,
  });
  const third = await run("failure");
  expect(existsSync(first)).toBe(false);
  expect(existsSync(second)).toBe(true);
  expect(existsSync(third)).toBe(true);
  expect(readdirSync(reports)).toContain("keep.json");
});

test("invalid versions and retention limits fail before recording an exit", async () => {
  const host = spawnNativeHost(binaryPath, { env: { MODE: "clean" } });
  await expect(attachCrashReporter(host, { appId, appVersion: "../bad" })).rejects.toThrow(
    "version",
  );
  for (const maxReports of [0, 2.2, 101]) {
    await expect(attachCrashReporter(host, { appId, appVersion, maxReports })).rejects.toThrow(
      "maxReports",
    );
  }
  await new Promise<void>((resolve) => host.onExit(() => resolve()));
});

test("a symlink at the report directory never receives a report", async () => {
  // Ensure the parent passes the ownership check even with a permissive umask.
  mkdirSync(dirname(reports), { recursive: true, mode: 0o700 });
  const outside = join(home, "other");
  mkdirSync(outside, { mode: 0o700 });
  symlinkSync(outside, reports);
  await expect(run("failure")).rejects.toThrow("Invalid application directory");
  expect(readdirSync(outside)).toEqual([]);
});
