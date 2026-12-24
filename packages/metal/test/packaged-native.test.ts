import { expect, test } from "bun:test";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { requestSingleInstance, type SecondLaunch } from "../src/index.ts";
import { buildApplication } from "../src/lib/build-application.ts";
import { instanceKey } from "../src/lib/instance-launch.ts";
import { windowsInstancePath } from "../src/lib/instance-mailbox.ts";

const host = process.env.MIRIN_METAL_TEST_HOST;

test.skipIf(!host).each([
  { compiled: "at run time", aot: false },
  { compiled: "ahead of time", aot: true },
])(
  "an app compiled $compiled finds its native host and delivers its arguments to the primary",
  async ({ aot }) => {
    if (!host) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const id = `dev.mirin.test${crypto.randomUUID()}`;
    const root = await realpath(await mkdtemp(join(tmpdir(), "mirin app ")));
    const launches: SecondLaunch[] = [];
    const owner = await requestSingleInstance(id, (launch) => {
      launches.push(launch);
    });
    if (!owner) throw new Error("Expected a unique test owner");
    try {
      const result = await buildApplication({
        host,
        id,
        entry: join(import.meta.dir, "fixtures/packaged.ts"),
        output: join(root, "Test App.app"),
        aot,
      });
      const app = process.platform === "darwin" ? join(result, "Contents/MacOS/app") : result;
      const args = ["A draft.txt", "résumé.txt"];
      const child = Bun.spawn([app, ...args], {
        cwd: root,
        env: { ...process.env, MIRIN_TEST_OWNER: id, MIRIN_METAL_TEST_HOST: undefined },
        stderr: "inherit",
        stdout: "pipe",
        timeout: 25_000,
      });
      expect(await child.exited).toBe(0);
      expect((await new Response(child.stdout).text()).trim()).toMatch(
        /^(unknown|lowPower|balanced|highPower)$/,
      );
      expect(launches).toEqual([{ args, cwd: root }]);
    } finally {
      await owner.release();
      const directory =
        process.platform === "win32"
          ? windowsInstancePath(id)
          : `/tmp/mirin-${process.geteuid?.()}-${instanceKey(id)}`;
      await rm(directory, { recursive: true, force: true, maxRetries: 3 });
      await rm(root, { recursive: true, force: true, maxRetries: 3 });
    }
  },
  90_000,
);
