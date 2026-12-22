/** The updater between a check and a restart. The checks and the swap have tests of their own. */
import { expect, test } from "bun:test";
import { UpdateFlow } from "../src/lib/update-flow.ts";
import { createUpdater, type UpdateStatus } from "../src/updater.ts";
import type { UpdateCandidate } from "../src/updates.ts";

type Found = UpdateCandidate | Error | null;

function candidate(release: string, parts: Partial<UpdateCandidate> = {}): UpdateCandidate {
  return {
    release,
    size: 1,
    sha256: "",
    hasFailed: false,
    stage: async (progress) => {
      for (const received of [0, 50, 100]) progress?.({ received, total: 100 });
      return "/tmp/release";
    },
    installAndRestart: async (quit) => {
      await quit();
      return false;
    },
    ...parts,
  };
}

function fixture(releases: Found[], quit = (): boolean => true) {
  const seen: UpdateStatus[] = [];
  const log: string[] = [];
  const flow = new UpdateFlow({
    async find() {
      const next = releases.shift() ?? null;
      if (next instanceof Error) throw next;
      return next;
    },
    settle: async () => log.push("settle"),
    quit: () => {
      log.push("quit");
      return quit();
    },
    reopen: () => log.push("reopen"),
    onError: (error, during) => log.push(`${during}: ${(error as Error).message}`),
  });
  flow.subscribe(() => seen.push(flow.status()));
  return { flow, seen, log };
}

const kinds = (seen: UpdateStatus[]): string[] => seen.map(({ kind }) => kind);

test("a release downloads by itself and waits for the person to restart", async () => {
  const { flow, seen, log } = fixture([candidate("0.2.0")]);
  await Promise.all([flow.check(false), flow.check(false)]);
  expect(kinds(seen)).toEqual(["checking", "downloading", "downloading", "downloading", "ready"]);
  expect(seen[2]).toEqual({ kind: "downloading", release: "0.2.0", share: 0.5 });
  // The replaced version is cleared before a new one is asked for, or it would block the swap.
  expect(log).toEqual(["settle"]);
  await flow.install();
  expect(log).toEqual(["settle", "quit"]);
  expect(flow.status()).toEqual({ kind: "ready", release: "0.2.0" });
});

test("a waiting release keeps its place and its files while a newer one is looked for", async () => {
  const { flow, seen, log } = fixture([
    candidate("0.9.0"),
    candidate("0.9.0"),
    new Error("offline"),
    candidate("0.10.0"),
  ]);
  await flow.check(false);
  seen.length = 0;
  await flow.check(false);
  await flow.check(false);
  expect(seen).toEqual([]);
  expect(log).toEqual(["settle", "check: offline"]);
  await flow.check(false);
  expect(seen).toEqual([{ kind: "ready", release: "0.10.0" }]);
});

test("a newer release that finishes during a declined installation is the one offered next", async () => {
  const swap = Promise.withResolvers<false>();
  const download = Promise.withResolvers<string>();
  const { flow, log } = fixture([
    candidate("0.2.0", { installAndRestart: () => swap.promise }),
    candidate("0.3.0", { stage: () => download.promise }),
  ]);
  await flow.check(false);
  const checking = flow.check(false);
  await Bun.sleep(1);
  const installing = flow.install();
  download.resolve("/tmp/next");
  await checking;
  expect(flow.status()).toEqual({ kind: "installing", release: "0.2.0" });
  swap.resolve(false);
  await installing;
  expect(flow.status()).toEqual({ kind: "ready", release: "0.3.0" });
  await flow.install();
  expect(log).toEqual(["settle", "quit"]);
  expect(flow.status()).toEqual({ kind: "ready", release: "0.3.0" });
});

test("a release this device went back from waits for the person, a newer one doesn't", async () => {
  const failed = candidate("0.2.0", { hasFailed: true });
  const { flow, seen } = fixture([failed, failed, candidate("0.2.1")]);
  await flow.check(false);
  expect(kinds(seen)).toEqual(["checking", "undone"]);
  await flow.check(true);
  expect(flow.status()).toEqual({ kind: "ready", release: "0.2.0" });
  await flow.check(false);
  expect(flow.status()).toEqual({ kind: "ready", release: "0.2.1" });
});

test("a failure says which step failed, and the next check starts over", async () => {
  const { flow, log } = fixture([
    new Error("offline"),
    null,
    candidate("0.2.0", { installAndRestart: undefined }),
  ]);
  await flow.check(false);
  expect(flow.status()).toEqual({ kind: "failed", during: "check" });
  await flow.check(false);
  expect(flow.status()).toMatchObject({ kind: "current", checkedAt: expect.any(Number) });
  await flow.check(false);
  expect(flow.status()).toEqual({ kind: "failed", during: "check" });
  expect(log.at(-1)).toContain("cannot install");
});

test("an app that closed for a failed installation opens again, an open one stays", async () => {
  const refused = candidate("0.2.0", {
    installAndRestart: async (quit) => {
      if (!(await quit())) return false;
      throw new Error("changed");
    },
  });
  const closed = fixture([refused]);
  await closed.flow.check(false);
  await closed.flow.install();
  expect(closed.flow.status()).toEqual({ kind: "failed", during: "install" });
  expect(closed.log).toEqual(["settle", "quit", "install: changed", "reopen"]);

  const kept = fixture([refused], () => false);
  await kept.flow.check(false);
  await kept.flow.install();
  expect(kept.flow.status()).toEqual({ kind: "ready", release: "0.2.0" });
  expect(kept.log).toEqual(["settle", "quit"]);

  const broken = fixture([refused], () => {
    throw new Error("unsaved");
  });
  await broken.flow.check(false);
  await broken.flow.install();
  expect(broken.log).toEqual(["settle", "quit", "install: unsaved"]);
});

test("a development run has no updates", async () => {
  const updater = createUpdater({
    appId: "test.mirin.editor",
    currentRelease: "0.1.0",
    manifestUrl: "https://example.invalid/update",
    publicKey: "",
    quit: () => {
      throw new Error("Unexpected quit");
    },
  });
  await updater.check();
  await updater.restart();
  expect(updater.status()).toEqual({ kind: "unsupported" });
  updater.stop();
});
