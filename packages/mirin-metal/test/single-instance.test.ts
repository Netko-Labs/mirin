import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";

import {
  type InstanceLock,
  requestSingleInstance,
  type SecondLaunch,
} from "../src/single-instance.ts";

const supported = process.platform === "darwin" || process.platform === "linux";
const localTest = test.skipIf(!supported);
let id: string;
let directory: string;
let lock: InstanceLock | null;

beforeEach(() => {
  id = `test.mirin.${crypto.randomUUID()}`;
  const key = new Bun.CryptoHasher("sha256").update(id).digest("hex").slice(0, 32);
  directory = `/tmp/mirin-${process.geteuid?.()}-${key}`;
  expect(existsSync(directory)).toBe(false);
  lock = null;
});

afterEach(async () => {
  await lock?.release();
  rmSync(directory, { recursive: true, force: true });
});

function startChild(mode: "primary" | "secondary") {
  const source = [
    `import { requestSingleInstance } from ${JSON.stringify(import.meta.resolve("../src/single-instance.ts"))}`,
    'const lock = await requestSingleInstance(process.env.TEST_APP_ID, () => {}, ["./notes.txt", "résumé", "a b"])',
    'console.log(lock ? "primary" : "secondary")',
    'if (process.env.MODE === "secondary") await lock?.release()',
  ].join(";\n");
  return Bun.spawn([process.execPath, "-e", source], {
    env: { ...process.env, TEST_APP_ID: id, MODE: mode },
    stdout: "pipe",
    stderr: "inherit",
  });
}

localTest(
  "secondary processes await delivery of their launch to the original instance",
  async () => {
    const received: SecondLaunch[] = [];
    lock = await requestSingleInstance(id, async (launch) => {
      await Bun.sleep(10);
      received.push(launch);
    });
    expect(lock).not.toBeNull();
    const children = [startChild("secondary"), startChild("secondary")];
    for (const child of children) {
      expect(await child.exited).toBe(0);
      expect(await new Response(child.stdout).text()).toBe("secondary\n");
    }
    const launch = { args: ["./notes.txt", "résumé", "a b"], cwd: process.cwd() };
    expect(received).toEqual([launch, launch]);
  },
);

localTest("a killed owner leaves a recoverable stale socket and no permanent lock", async () => {
  const child = startChild("primary");
  try {
    const { value } = await child.stdout.getReader().read();
    expect(new TextDecoder().decode(value)).toContain("primary");
  } finally {
    child.kill("SIGKILL");
    await child.exited;
  }
  lock = await requestSingleInstance(id, () => {});
  expect(lock).not.toBeNull();
  await Promise.all([lock?.release(), lock?.release()]);
  lock = await requestSingleInstance(id, () => {});
  expect(lock).not.toBeNull();
  expect(await requestSingleInstance(id, () => {})).toBeNull();
});

localTest(
  "malformed input and receiver failures are never acknowledged as successful",
  async () => {
    let attempts = 0;
    lock = await requestSingleInstance(id, () => {
      attempts++;
      throw new Error("receiver failed");
    });
    for (const body of ["{", '{"cwd":"relative","args":[]}', '{"cwd":"/","args":[1]}']) {
      const reply = await fetch("http://localhost/v1/launch", {
        unix: `${directory}/launch.sock`,
        method: "POST",
        body,
        keepalive: false,
      });
      expect(reply.status).toBe(400);
    }
    expect(attempts).toBe(0);
    await expect(requestSingleInstance(id, () => {}, ["ok"])).rejects.toThrow("declined");
    await expect(requestSingleInstance(id, () => {}, ["a\0"])).rejects.toThrow("arguments");
    await expect(requestSingleInstance(id, () => {}, ["x".repeat(65536)])).rejects.toThrow(
      "64 KiB",
    );
    expect(attempts).toBe(1);
  },
);

localTest(
  "an unexpected file at the socket path is preserved and failed setup frees the lock",
  async () => {
    mkdirSync(directory, { mode: 0o700 });
    const socket = `${directory}/launch.sock`;
    writeFileSync(socket, "keep me");
    await expect(requestSingleInstance(id, () => {})).rejects.toThrow("socket");
    expect(await Bun.file(socket).text()).toBe("keep me");
    rmSync(socket);
    lock = await requestSingleInstance(id, () => {});
    expect(lock).not.toBeNull();
  },
);
