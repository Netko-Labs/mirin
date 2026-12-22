import { expect, test } from "bun:test";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { spawnNativeHost } from "../src/host.ts";
import type { HostExit } from "../src/types.ts";

/** A stand-in host running `body` as a shell script; resolves with how it ended. */
async function ended(body: string): Promise<HostExit | undefined> {
  const dir = mkdtempSync(join(tmpdir(), "mirin-exit-"));
  try {
    const script = join(dir, "host");
    writeFileSync(script, `#!/bin/sh\n${body}\n`);
    chmodSync(script, 0o755);
    const host = spawnNativeHost(script, { onStderr: () => {} });
    return await new Promise<HostExit | undefined>((resolve) => host.onExit(resolve));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a host that exits says its exit code", async () => {
  expect(await ended("exit 3")).toEqual({ code: 3, signal: null });
  expect(await ended("exit 0")).toEqual({ code: 0, signal: null });
});

test("a host a signal ended says the signal", async () => {
  expect(await ended("kill -SEGV $$")).toEqual({ code: null, signal: "SIGSEGV" });
});
