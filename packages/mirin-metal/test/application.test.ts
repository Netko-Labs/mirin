import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { type Application, createApplication } from "../src/application.ts";

let directory: string;
let app: Application;

beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), "mirin-application-"));
  const binaryPath = join(directory, "host");
  // Relay host events on demand and fail if the controlling options weren't set.
  writeFileSync(
    binaryPath,
    '#!/bin/sh\n[ "$MIRIN_METAL_CLOSE" = ask ] && [ "$MIRIN_METAL_APP_ID" = dev.mirin.test ] || exit 1\nwhile IFS= read -r line; do\n  [ "$line" = exit ] && exit 2\n  printf "%s\\n" "$line"\ndone\n',
    { mode: 0o755 },
  );
  app = createApplication({ binaryPath, appId: "dev.mirin.test" });
});

afterEach(async () => {
  await Promise.all(
    app.list().map(async (name) => {
      const host = app.get(name);
      if (!host) return;
      const exited = new Promise<void>((resolve) => host.onExit(() => resolve()));
      host.close();
      await exited;
    }),
  );
  rmSync(directory, { recursive: true, force: true });
});

test("names stay reserved until exit and can then be reused", async () => {
  expect(() => app.open(" ")).toThrow("window name");
  const first = app.open("editor");
  const second = app.open("settings");
  expect(app.get("editor")).toBe(first);
  expect(() => app.open("editor")).toThrow("already in use");
  expect(app.list()).toEqual(["editor", "settings"]);
  const closing = app.close("editor");
  expect(app.list()).toEqual(["editor", "settings"]);
  expect(await closing).toBe(true);
  expect(app.get("editor")).toBeUndefined();
  expect(app.get("settings")).toBe(second);
  expect(await app.close("editor")).toBe(false);
  expect(app.open("editor")).not.toBe(first);
  expect(app.list()).toEqual(["settings", "editor"]);
});

test("OS close requests and app.close share the pending decision", async () => {
  const decision = Promise.withResolvers<boolean>();
  const prompted = Promise.withResolvers<void>();
  const reasons: string[] = [];
  const host = app.open("editor", {
    env: { MIRIN_METAL_CLOSE: "now", MIRIN_METAL_APP_ID: "other.id" },
    beforeClose(reason) {
      reasons.push(reason);
      prompted.resolve();
      return decision.promise;
    },
  });
  host.send('{"type":"close-request","nodeId":"root"}');
  await prompted.promise;
  const closing = app.close("editor");
  expect(app.close("editor")).toBe(closing);
  const quitting = app.quit();
  decision.resolve(false);
  expect(await closing).toBe(false);
  expect(await quitting).toBe(false);
  expect(app.get("editor")).toBe(host);
  expect(reasons).toEqual(["close"]);
});

test("a late veto keeps all windows open and permits retry", async () => {
  const reasons: string[] = [];
  let allow = false;
  app.open("first", {
    beforeClose: (reason) => {
      reasons.push(reason);
      return true;
    },
  });
  app.open("second", { beforeClose: async () => allow });
  const quitting = app.quit();
  expect(app.quit()).toBe(quitting);
  expect(app.close("first")).toBe(quitting);
  expect(() => app.open("too late")).toThrow("quitting");
  expect(await quitting).toBe(false);
  expect(app.list()).toEqual(["first", "second"]);
  app.open("third");
  allow = true;
  expect(await app.quit()).toBe(true);
  expect(reasons).toEqual(["quit", "quit"]);
  expect(app.list()).toEqual([]);
  expect(() => app.open("after quit")).toThrow("quitting");
});

test("a failed decision leaves the application usable", async () => {
  let attempts = 0;
  app.open("editor", {
    beforeClose() {
      if (++attempts === 1) throw new Error("prompt failed");
      return true;
    },
  });
  await expect(app.quit()).rejects.toThrow("prompt failed");
  expect(app.list()).toEqual(["editor"]);
  expect(await app.close("editor")).toBe(true);
});

test("an edit invalidates close consent while a decision is pending", async () => {
  for (const action of ["close", "quit"] as const) {
    const prompted = Promise.withResolvers<void>();
    const answer = Promise.withResolvers<boolean>();
    const confirm = () => {
      prompted.resolve();
      return answer.promise;
    };
    const host = app.open("document", { beforeClose: action === "close" ? confirm : () => true });
    if (action === "quit") app.open("other", { beforeClose: confirm });
    const closing = action === "quit" ? app.quit() : app.close("document");
    await prompted.promise;
    const edited = Promise.withResolvers<void>();
    host.onEvent((e) => {
      if (e.type === "change") edited.resolve();
    });
    host.send('{"type":"change","nodeId":"field","value":"new draft"}');
    await edited.promise;
    answer.resolve(true);
    expect(await closing).toBe(false);
    expect(app.get("document")).toBe(host);
    expect(await app.close("document")).toBe(true);
  }
});

test("a host that exits during confirmation releases its name and pending decision", async () => {
  const prompted = Promise.withResolvers<void>();
  const late = Promise.withResolvers<boolean>();
  const host = app.open("editor", {
    beforeClose() {
      prompted.resolve();
      return late.promise;
    },
  });
  const closed = app.close("editor");
  await prompted.promise;
  host.send("exit");
  expect(await closed).toBe(true);
  const replacement = app.open("editor");
  late.resolve(true);
  await Promise.resolve();
  expect(app.get("editor")).toBe(replacement);
});
