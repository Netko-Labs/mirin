/** A release that dies before it proves itself gives its place back. */
import { afterEach, beforeEach, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { mkdir, mkdtemp, readdir, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { resolveAppPaths } from "../src/lib/app-directories.ts";
import { buildApplication } from "../src/lib/build-application.ts";
import { removePrevious, tryRelease } from "../src/lib/update-previous.ts";
import { hasFailed, readTrial, writeTrial } from "../src/lib/update-trial.ts";

const posix = test.skipIf(process.platform === "win32" || !process.geteuid?.());
const id = "test.mirin.trial";
let dir = "";
let root = "";
let cache = "";

beforeEach(async () => {
  dir = await realpath(await mkdtemp(join(tmpdir(), "metal-trial-")));
  root = join(dir, "Trial.app");
  cache = join(dir, "cache");
});
afterEach(() => rm(dir, { recursive: true, force: true }));

/** Release 2 in place and release 1 beside it, as an installation leaves them. */
async function installed(): Promise<void> {
  const previous = join(`${root}.previous`, basename(root));
  await mkdir(root);
  await mkdir(previous, { recursive: true, mode: 0o700 });
  await writeFile(join(root, "version"), "two");
  await writeFile(join(previous, "version"), "one");
}

const version = (): Promise<string> => readFile(join(root, "version"), "utf8");

async function deadPid(): Promise<number> {
  const child = Bun.spawn(["/usr/bin/true"]);
  await child.exited;
  return child.pid;
}

function starts(release: number, verify = async (): Promise<void> => {}) {
  let restarts = 0;
  const run = tryRelease(root, cache, release, {
    verify,
    restart: () => {
      restarts++;
      throw new Error("restarted");
    },
  });
  return run.then(
    () => ({ restarts, error: "" }),
    (error: unknown) => ({ restarts, error: String(error) }),
  );
}

test("a trial remembers versions and numbers alike", () => {
  writeTrial(cache, { state: "failed", release: "0.2.0-alpha.1" });
  expect(hasFailed(cache, "0.2.0-alpha.1")).toBe(true);
  expect(hasFailed(cache, "0.2.0")).toBe(false);
  writeTrial(cache, { state: "failed", release: 6 });
  expect(hasFailed(cache, 6)).toBe(true);
});

posix("a start is on trial only while the version it replaced is kept", async () => {
  await mkdir(root);
  await starts(2);
  expect(readTrial(cache)).toBeUndefined();
  await rm(root, { recursive: true });

  await installed();
  expect(await starts(2)).toEqual({ restarts: 0, error: "" });
  expect(readTrial(cache)).toEqual({ state: "started", release: 2, pid: process.pid });
  expect(await removePrevious(root, cache)).toBe(true);
  expect(readTrial(cache)).toBeUndefined();
  expect(await version()).toBe("two");
});

posix("a second copy started during the trial changes nothing", async () => {
  await installed();
  const first = Bun.spawn(["sleep", "30"]);
  try {
    const trial = { state: "started", release: 2, pid: first.pid } as const;
    writeTrial(cache, trial);
    expect(await starts(2)).toEqual({ restarts: 0, error: "" });
    expect(readTrial(cache)).toEqual(trial);
  } finally {
    first.kill();
  }
});

posix("a crash goes back, and a restart that fails keeps the release that runs", async () => {
  await installed();
  writeTrial(cache, { state: "started", release: 2, pid: await deadPid() });
  const own = { state: "started", release: 2, pid: process.pid } as const;
  const refuse = async (): Promise<void> => {
    expect(readTrial(cache)).toEqual(own);
    throw new Error("changed");
  };
  expect(await starts(2, refuse)).toEqual({ restarts: 0, error: "Error: changed" });
  // It runs on, and a second copy has to see that.
  expect(readTrial(cache)).toEqual(own);

  let seen = "";
  const back = tryRelease(root, cache, 2, {
    verify: async () => {},
    restart: () => {
      seen = readFileSync(join(root, "version"), "utf8");
      throw new Error("restarted");
    },
  });
  await expect(back).rejects.toThrow("restarted");
  expect(seen).toBe("one");
  expect(await version()).toBe("two");
  expect(hasFailed(cache, 2)).toBe(true);
  // Trying it again is a new trial, not another way back.
  expect(await starts(2)).toEqual({ restarts: 0, error: "" });
  expect(readTrial(cache)?.state).toBe("started");
});

posix("the older version remembers the failure and is never on trial for it", async () => {
  await installed();
  writeTrial(cache, { state: "started", release: 3, pid: await deadPid() });
  expect(await starts(2)).toEqual({ restarts: 0, error: "" });
  expect(await removePrevious(root, cache)).toBe(true);
  expect(hasFailed(cache, 3)).toBe(true);
  expect(hasFailed(cache, 4)).toBe(false);
});

posix("an unreadable record starts a new trial", async () => {
  await installed();
  await mkdir(join(cache, "update-trial"), { recursive: true, mode: 0o700 });
  for (const text of [
    "",
    "{",
    "null",
    '{"state":"started","release":2}',
    '{"release":2,"pid":1}',
  ]) {
    await writeFile(join(cache, "update-trial/trial.json"), text);
    expect(await starts(2)).toEqual({ restarts: 0, error: "" });
    expect(readTrial(cache)).toMatchObject({ state: "started", release: 2 });
  }
});

posix(
  "a packaged release that crashes while it loads goes back on its next start",
  async () => {
    const updates = JSON.stringify(join(import.meta.dir, "../src/updates.ts"));
    const entry = async (release: number, body: string): Promise<string> => {
      await writeFile(join(dir, `body-${release}.ts`), body);
      const path = join(dir, `entry-${release}.ts`);
      await writeFile(
        path,
        `import { rollBackFailedUpdate } from ${updates};
        await rollBackFailedUpdate(${JSON.stringify(id)}, ${release});
        await import("./body-${release}.ts");`,
      );
      return path;
    };
    const host = "/usr/bin/true";
    const previous = join(`${root}.previous`, basename(root));
    await mkdir(`${root}.previous`, { mode: 0o700 });
    const quit = `if (process.argv.includes("--quit")) process.exit(0);`;
    await Promise.all([
      buildApplication({
        id,
        host,
        output: root,
        entry: await entry(2, `${quit} console.log("two"); throw new Error("broken release");`),
      }),
      buildApplication({
        id,
        host,
        output: previous,
        entry: await entry(1, `console.log("one", process.argv.slice(2).join(" "));`),
      }),
    ]);
    const env = { ...process.env, HOME: dir, XDG_CACHE_HOME: join(dir, "xdg") };
    const start = async (...args: string[]) => {
      const app = join(root, process.platform === "darwin" ? "Contents/MacOS" : "", "app");
      const child = Bun.spawn([app, ...args], { env, stdout: "pipe", stderr: "pipe" });
      const [code, out, err] = await Promise.all([
        child.exited,
        new Response(child.stdout).text(),
        new Response(child.stderr).text(),
      ]);
      return { code, out: out.trim(), err };
    };
    // Quitting in order is not a crash, however early.
    expect((await start("--quit")).code).toBe(0);
    const crash = await start();
    expect(crash).toMatchObject({ code: 1, out: "two" });
    expect(crash.err).toContain("broken release");
    const back = await start("letter.txt");
    expect(back).toEqual({ code: 0, out: "one letter.txt", err: "" });
    expect((await start()).out).toBe("one");
    expect(hasFailed(resolveAppPaths(id, process.platform, env).cache, 2)).toBe(true);
    expect(await readdir(`${root}.previous`)).toEqual([basename(root)]);
  },
  90_000,
);
