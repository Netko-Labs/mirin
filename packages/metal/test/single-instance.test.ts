import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { encodeLaunch, parseLaunch } from "../src/lib/instance-launch.ts";
import { requestMailbox, windowsInstancePath } from "../src/lib/instance-mailbox.ts";

import {
  type InstanceLock,
  requestSingleInstance,
  type SecondLaunch,
} from "../src/single-instance.ts";

const unix = process.platform === "darwin" || process.platform === "linux";
const unixTest = test.skipIf(!unix);
const localTest = test.skipIf(!unix && process.platform !== "win32");
let id: string;
let directory: string;
let lock: InstanceLock | null;

beforeEach(() => {
  id = `test.mirin.${crypto.randomUUID()}`;
  const key = new Bun.CryptoHasher("sha256").update(id).digest("hex").slice(0, 32);
  directory =
    process.platform === "win32"
      ? windowsInstancePath(id)
      : `/tmp/mirin-${process.geteuid?.()}-${key}`;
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
      expect((await new Response(child.stdout).text()).trim()).toBe("secondary");
    }
    const launch = { args: ["./notes.txt", "résumé", "a b"], cwd: process.cwd() };
    expect(received).toEqual([launch, launch]);
  },
);

localTest("a killed owner leaves no permanent lock", async () => {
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

unixTest("malformed input and receiver failures are never acknowledged as successful", async () => {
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
  await expect(requestSingleInstance(id, () => {}, ["x".repeat(65536)])).rejects.toThrow("64 KiB");
  expect(attempts).toBe(1);
});

unixTest(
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

// Exercise the Windows transport on every CI runner with an isolated local
// directory. Public API tests above use the real profile on Windows.
const cwd = "C:\\Users\\Me\\Desktop";
const body = encodeLaunch(["./notes.txt", "résumé", "a b"], cwd, true);

function mailboxFixture(): void {
  directory = mkdtempSync(join(tmpdir(), "mirin-mailbox-"));
}

function mailboxChild(mode: "owner" | "sender") {
  const source = [
    `import { requestMailbox } from ${JSON.stringify(import.meta.resolve("../src/lib/instance-mailbox.ts"))}`,
    "const lock = await requestMailbox(process.env.TEST_DIRECTORY, () => {}, process.env.TEST_BODY)",
    'console.log(lock ? "owner" : "sender")',
    'if (process.env.MODE === "sender") await lock?.release()',
  ].join(";\n");
  return Bun.spawn([process.execPath, "-e", source], {
    env: { ...process.env, TEST_DIRECTORY: directory, TEST_BODY: body, MODE: mode },
    stdout: "pipe",
    stderr: "inherit",
  });
}

test("Windows accepts only drive-absolute launch directories and bounds UTF-8 messages", () => {
  expect(parseLaunch({ cwd, args: [] }, true)).toEqual({ cwd, args: [] });
  for (const invalid of [
    "D:relative",
    "/tmp",
    "\\relative",
    "D:\\\0",
    "\\\\server\\share",
    "\\\\?\\D:\\",
  ]) {
    expect(parseLaunch({ cwd: invalid, args: [] }, true)).toBeNull();
  }
  expect(() => encodeLaunch(["\0"], cwd, true)).toThrow("arguments");
  expect(() => encodeLaunch(["é".repeat(32768)], cwd, true)).toThrow("64 KiB");
});

test("Windows mailbox acknowledges concurrent process launches only after delivery", async () => {
  mailboxFixture();
  const received: SecondLaunch[] = [];
  lock = await requestMailbox(
    directory,
    async (launch) => {
      await Bun.sleep(10);
      received.push(launch);
    },
    body,
  );
  expect(lock).not.toBeNull();
  const children = Array.from({ length: 4 }, () => mailboxChild("sender"));
  for (const child of children) {
    expect(await child.exited).toBe(0);
    expect((await new Response(child.stdout).text()).trim()).toBe("sender");
  }
  expect(received).toEqual(children.map(() => JSON.parse(body)));
});

test("Windows mailbox rejects invalid launches and reports callback failures once", async () => {
  mailboxFixture();
  let attempts = 0;
  lock = await requestMailbox(
    directory,
    () => {
      attempts++;
      throw new Error("receiver failed");
    },
    body,
  );
  for (const message of ["{", '{"cwd":"C:relative","args":[]}', '{"cwd":"C:/","args":[1]}', body]) {
    await expect(requestMailbox(directory, () => {}, message)).rejects.toThrow("declined");
  }
  await expect(requestMailbox(directory, () => {}, "x".repeat(65537))).rejects.toThrow();
  expect(attempts).toBe(1);
});

test("Windows ownership recovers after a crash and repeated release", async () => {
  mailboxFixture();
  const child = mailboxChild("owner");
  try {
    const { value } = await child.stdout.getReader().read();
    expect(new TextDecoder().decode(value)).toContain("owner");
  } finally {
    child.kill("SIGKILL");
    await child.exited;
  }
  lock = await requestMailbox(directory, () => {}, body);
  expect(lock).not.toBeNull();
  await Promise.all([lock?.release(), lock?.release()]);
  lock = await requestMailbox(directory, () => {}, body);
  expect(lock).not.toBeNull();
  expect(await requestMailbox(directory, () => {}, body)).toBeNull();
});

test("a failed Windows mailbox setup frees the lock and preserves an unexpected file", async () => {
  mailboxFixture();
  const mailbox = join(directory, "mailbox.db");
  writeFileSync(mailbox, "keep me");
  await expect(requestMailbox(directory, () => {}, body)).rejects.toThrow();
  expect(await Bun.file(mailbox).text()).toBe("keep me");
  rmSync(mailbox);
  lock = await requestMailbox(directory, () => {}, body);
  expect(lock).not.toBeNull();
});

test("a new Windows owner never replays a launch interrupted during delivery", async () => {
  mailboxFixture();
  const started = Promise.withResolvers<void>();
  const finish = Promise.withResolvers<void>();
  lock = await requestMailbox(
    directory,
    async () => {
      started.resolve();
      await finish.promise;
    },
    body,
  );
  const child = mailboxChild("sender");
  try {
    await started.promise;
  } finally {
    child.kill("SIGKILL");
    await child.exited;
    await lock?.release();
    finish.resolve();
  }
  const delivered: string[][] = [];
  lock = await requestMailbox(
    directory,
    ({ args }) => {
      delivered.push(args);
    },
    body,
  );
  expect(await requestMailbox(directory, () => {}, encodeLaunch(["fresh"], cwd, true))).toBeNull();
  expect(delivered).toEqual([["fresh"]]);
});

test("a busy Windows mailbox retries only the receipt after the callback finishes", async () => {
  const { Database } = await import("bun:sqlite");
  mailboxFixture();
  const started = Promise.withResolvers<void>();
  const finish = Promise.withResolvers<void>();
  let calls = 0;
  lock = await requestMailbox(
    directory,
    async () => {
      calls++;
      started.resolve();
      await finish.promise;
    },
    body,
  );
  const response = requestMailbox(directory, () => {}, body);
  await started.promise;
  const competing = new Database(join(directory, "mailbox.db"));
  try {
    competing.exec("BEGIN IMMEDIATE");
    finish.resolve();
    await Bun.sleep(80);
  } finally {
    competing.close();
  }
  expect(await response).toBeNull();
  expect(calls).toBe(1);
});
