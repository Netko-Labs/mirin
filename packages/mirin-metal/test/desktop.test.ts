import { describe, expect, test } from "bun:test";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { DesktopError, type DesktopErrorCode } from "../src/desktop.ts";
import { parseNativeEvent } from "../src/host.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

const protocol = { type: "protocol", nodeId: "root", patches: 1, desktop: 1 } as const;
const directory = tmpdir();
const file = join(directory, "Report #1.txt");

function recording() {
  const lines: unknown[] = [];
  const channel = desktopChannel(async (line) => {
    lines.push(JSON.parse(line));
  });
  function result(id: number, result: unknown): void {
    channel.receive({ type: "desktop", id, result });
  }
  return { channel, lines, desktop: channel.services, result };
}

async function fails(request: Promise<unknown>, code: DesktopErrorCode): Promise<void> {
  const error: unknown = await request.catch((err: unknown) => err);
  expect(error).toBeInstanceOf(DesktopError);
  expect(error).toMatchObject({ code });
}

describe("desktop protocol negotiation", () => {
  test("the version is explicit and independent of the existing flags", () => {
    expect(parseNativeEvent(JSON.stringify(protocol))).toEqual(protocol);
    for (const desktop of [true, "1", 0, 2, {}, null]) {
      expect(parseNativeEvent(JSON.stringify({ ...protocol, desktop, settle: true }))).toEqual({
        type: "protocol",
        nodeId: "root",
        patches: 1,
        settle: true,
      });
    }
  });

  test("queues before negotiation and matches out-of-order replies exactly once by host and id", async () => {
    const a = recording();
    const b = recording();
    const first = a.desktop.readText();
    const second = a.desktop.openDialog();
    const other = b.desktop.readText();
    expect(a.lines).toEqual([]);
    a.channel.announce(1);
    b.channel.announce(1);
    expect(a.lines).toEqual([
      { desktop: { id: 1, op: "readText" } },
      { desktop: { id: 2, op: "openDialog", directory: false, multiple: false } },
    ]);
    a.channel.receive({ type: "other", id: 1, result: null });
    a.result(0.9, null);
    a.result(2, [file]);
    a.result(2, null);
    b.result(1, "other");
    a.result(1, "text");
    expect(await Promise.all([first, second, other])).toEqual(["text", [file], "other"]);
  });

  test("does not send an operation to an older or silent host", async () => {
    const { channel, lines, desktop } = recording();
    const queued = desktop.readText();
    channel.announce(undefined);
    await fails(queued, "unsupported");
    await fails(desktop.minimize(), "unsupported");
    expect(lines).toEqual([]);

    const silent = desktopChannel(
      async (line) => {
        lines.push(line);
      },
      { handshakeMs: 2 },
    );
    await fails(silent.services.focus(), "unsupported");
    expect(lines).toEqual([]);
    // Only new requests can run after a late announcement.
    silent.announce(1);
    const newRequest = silent.services.readText();
    expect(lines).toHaveLength(1);
    silent.receive({ type: "desktop", id: 1, result: null });
    expect(await newRequest).toBeNull();
  });

  test("a transport failure or closed host releases waiting and in-flight calls", async () => {
    const { channel, desktop } = recording();
    const waiting = desktop.readText();
    channel.close();
    channel.announce(1);
    await fails(waiting, "unavailable");
    await fails(desktop.focus(), "unavailable");

    const failed = desktopChannel(async () => {
      throw new Error("stdin ended");
    });
    failed.announce(1);
    await fails(failed.services.minimize(), "unavailable");
    const live = recording();
    live.channel.announce(1);
    const inflight = live.desktop.openDialog();
    live.channel.close();
    live.result(1, [file]);
    await fails(inflight, "unavailable");
  });

  test("late replies cannot reach a new caller after timeout", async () => {
    const channel = desktopChannel(async () => {}, { requestMs: 2, dialogMs: 2 });
    channel.announce(1);
    await fails(channel.services.focus(), "timeout");
    await fails(channel.services.openDialog(), "timeout");
    const fresh = channel.services.readText();
    channel.receive({ type: "desktop", id: 2, result: "stale" });
    channel.receive({ type: "desktop", id: 3, result: "fresh" });
    expect(await fresh).toBe("fresh");
  });
});

describe("desktop request validation", () => {
  test("rejects malformed arguments without writing them", async () => {
    const { channel, desktop, lines } = recording();
    channel.announce(1);
    for (const url of [
      "https://",
      "http:site",
      "https:///site",
      "file:///tmp",
      "http://user:pass@example.test",
      "https://x/\nfoo",
      "https://site\\x",
      "mailto:user@example.test",
    ]) {
      await fails(desktop.openExternal(url), "invalid");
    }
    for (const path of ["", "relative", "file:///tmp", "/tmp/line\nbreak", "/tmp/null\0"]) {
      await fails(desktop.openPath(path), "invalid");
      await fails(desktop.revealPath(path), "invalid");
      await fails(desktop.saveDialog({ directory: path, name: "readme" }), "invalid");
    }
    for (const name of ["", ".", "..", "foo:bar", "a/b", "a\\b", "\0", "\n"]) {
      await fails(desktop.saveDialog({ directory, name }), "invalid");
    }
    await fails(desktop.writeText("bad\0"), "invalid");
    await fails(desktop.writeText("\ud800"), "invalid");
    await fails(desktop.notify(" ", "body"), "invalid");
    await fails(desktop.notify("Alert", "bad\0"), "invalid");
    // @ts-expect-error A plain JS caller can supply an invalid flag.
    await fails(desktop.openDialog({ multiple: 1 }), "invalid");
    // @ts-expect-error A plain JS caller can omit the entire save request.
    await fails(desktop.saveDialog(), "invalid");
    // @ts-expect-error Do not coerce a string into a boolean.
    await fails(desktop.preventIdleSleep("false"), "invalid");
    expect(lines).toEqual([]);
  });

  test("serializes only the expected fields and accepts null acknowledgements", async () => {
    const { channel, desktop, lines, result } = recording();
    channel.announce(1);
    const operations = [
      desktop.writeText("One\ntwo 🍵"),
      desktop.openExternal("HTTPS://EXAMPLE.TEST"),
      desktop.openPath(file),
      desktop.revealPath(file),
      desktop.focus(),
      desktop.minimize(),
      desktop.toggleZoom(),
      desktop.toggleFullScreen(),
      desktop.notify("Ready", "Details"),
      desktop.preventIdleSleep(true),
    ];
    const commands = [
      { op: "writeText", text: "One\ntwo 🍵" },
      { op: "openExternal", url: "https://example.test/" },
      { op: "openPath", path: file },
      { op: "revealPath", path: file },
      { op: "focus" },
      { op: "minimize" },
      { op: "toggleZoom" },
      { op: "toggleFullScreen" },
      { op: "notify", title: "Ready", body: "Details" },
      { op: "preventIdleSleep", enabled: true },
    ];
    expect(lines).toEqual(commands.map((command, i) => ({ desktop: { id: i + 1, ...command } })));
    operations.forEach((_, i) => {
      result(i + 1, null);
    });
    expect(await Promise.all(operations)).toEqual(operations.map(() => undefined));
  });

  test("handles picker cancellation separately from errors", async () => {
    const { channel, desktop, lines, result } = recording();
    channel.announce(1);
    const save = { directory, name: "accepted.txt" };
    const open = { directory: true, multiple: true };
    const requests = [
      desktop.openDialog(open),
      desktop.saveDialog(save),
      desktop.saveDialog(save),
      desktop.openDialog(),
    ];
    expect(lines.slice(0, 2)).toEqual([
      { desktop: { id: 1, op: "openDialog", ...open } },
      { desktop: { id: 2, op: "saveDialog", ...save } },
    ]);
    result(1, [directory, join(directory, "other")]);
    result(2, file);
    result(3, null);
    result(4, null);
    expect(await Promise.all(requests)).toEqual([
      [directory, join(directory, "other")],
      file,
      null,
      null,
    ]);
  });
});

describe("desktop reply validation", () => {
  test("accepts only known host errors and a single outcome", async () => {
    const { channel, desktop } = recording();
    channel.announce(1);
    let id = 0;
    for (const error of ["failed", "unsupported", "unavailable", "invalid"] as const) {
      const req = desktop.readText();
      channel.receive({ type: "desktop", id: ++id, error });
      await fails(req, error);
    }
    for (const fields of [
      {},
      { error: "timeout" },
      { error: "failed", result: null },
      { result: 17 },
    ]) {
      const req = desktop.readText();
      channel.receive({ type: "desktop", id: ++id, ...fields });
      await fails(req, "protocol");
    }
  });

  test("checks payloads against the original request", async () => {
    const { channel, desktop, result } = recording();
    channel.announce(1);
    const bounds = { x: -120, y: 0, width: 120, height: 95 };
    const screen = { ...bounds, id: 0, scale: 2, workArea: bounds };
    const screens = [screen, { ...screen, id: 1, scale: null }];
    const displays = desktop.displays();
    const mode = desktop.powerMode();
    result(1, screens);
    result(2, "lowPower");
    expect(await displays).toEqual(screens);
    expect(await mode).toBe("lowPower");
    let id = 2;
    for (const invalid of [
      { id: -1 },
      { scale: 0 },
      { scale: "2" },
      { x: Number.POSITIVE_INFINITY },
      { height: 0 },
      { workArea: null },
    ]) {
      const req = desktop.displays();
      result(++id, [{ ...screen, ...invalid }]);
      await fails(req, "protocol");
    }
    const malformed: Array<[Promise<unknown>, unknown]> = [
      [desktop.openDialog(), [file, file]],
      [desktop.openDialog(), ["relative"]],
      [desktop.saveDialog({ directory, name: "file" }), "relative"],
      [desktop.powerMode(), "future"],
      [desktop.focus(), true],
    ];
    for (const [req, value] of malformed) {
      result(++id, value);
      await fails(req, "protocol");
    }
  });
});
