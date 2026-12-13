import { expect, test } from "bun:test";

import { NativeEventTimeline, observeTimeline } from "../src/event-timeline.ts";
import { parseNativeEvent, spawnNativeHost } from "../src/host.ts";

const bounds = { x: 5, y: 6, width: 120, height: 40 };

function frame(at: number): string {
  return `[mirin-metal trace] ${at}.0 render 800x600 took 0.30ms, frame 1.25ms, retained subtrees 1 built`;
}

test("a trace joins pending inputs to their host's first subsequent frame", () => {
  const timeline = new NativeEventTimeline();
  const first = timeline[observeTimeline]();
  const second = timeline[observeTimeline]();
  first.event({ type: "press", nodeId: "23" }, bounds);
  first.event({ type: "change", nodeId: "24", value: "private text" });
  first.event({ type: "imageerror", nodeId: "25", error: "private error" });
  second.event({ type: "press", nodeId: "26" });
  first.trace(frame(1));
  first.trace("[mirin-metal trace] invalid render private");
  expect(timeline.entries().map((entry) => entry.frame)).toEqual([null, null, null]);

  const at = Date.now() + 4;
  first.trace(frame(at));
  first.trace(frame(at + 1));
  const entries = timeline.entries();
  expect(entries.map((entry) => entry.frame?.at)).toEqual([at, at, undefined]);
  expect(entries[0]?.frame?.latencyMs).toEqual(at - (entries[0]?.receivedAt ?? 0));
  expect(JSON.stringify(entries)).not.toContain("private");
  const root = { nodeId: (testID: string) => (testID === "button" ? "23" : undefined) };
  expect(timeline.inspect(root, "button")).toEqual(timeline.entries("23"));
  expect(timeline.inspect(root, "missing")).toEqual([]);
  expect(timeline.entries("23")[0]?.bounds).toEqual(bounds);
  expect(timeline.entries("24")[0]?.bounds).toBeNull();
  entries.splice(0);
  expect(timeline.entries()).toHaveLength(3);
});

test("timeline eviction, snapshot isolation and clearing apply to pending inputs too", () => {
  for (const invalid of [0, 0.5, 4097, Number.NaN]) {
    expect(() => new NativeEventTimeline(invalid)).toThrow(RangeError);
  }
  const timeline = new NativeEventTimeline(2);
  const host = timeline[observeTimeline]();
  for (const nodeId of ["1", "2", "3", "private payload"])
    host.event({ type: "press", nodeId }, bounds);
  expect(timeline.entries().map(({ sequence }) => sequence)).toEqual([2, 3]);
  const snapshot = timeline.entries()[0];
  if (snapshot?.bounds) snapshot.bounds.x = 99;
  expect(timeline.entries()[0]?.bounds?.x).toBe(5);
  timeline.clear();
  host.trace(frame(Date.now()));
  expect(timeline.entries()).toEqual([]);
});

test("the opt-in transport retains geometry and timing without input or stderr content", async () => {
  const timeline = new NativeEventTimeline();
  const stderr: string[] = [];
  const host = spawnNativeHost(`${import.meta.dir}/fixtures/diagnostic-host.ts`, {
    timeline,
    env: { TEST_INTERACTION: "1" },
    onStderr: (line) => stderr.push(line),
  });
  try {
    host.onEvent((event) => {
      if (event.type === "change") host.simulate({ kind: "layout" });
    });
    const exit = await new Promise<number | null>((resolve) =>
      host.onExit(({ code }) => resolve(code)),
    );
    expect(exit).toBe(42);
    expect(stderr).toContain("private error details");
    const entries = timeline.entries();
    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({
      nodeId: "23",
      type: "change",
      bounds,
      frame: { renderMs: 0.3, frameMs: 1.25 },
    });
    expect(JSON.stringify(entries)).not.toContain("private");
  } finally {
    host.close();
  }
});

test("host version is optional metadata, independent of protocol features", () => {
  const base = {
    type: "protocol" as const,
    nodeId: "root" as const,
    patches: 1,
    settle: true as const,
  };
  for (const hostVersion of [null, true, "1.0.0\nprivate", `1.2.3-${"x".repeat(96)}`]) {
    expect(parseNativeEvent(JSON.stringify({ ...base, hostVersion }))).toEqual(base);
  }
  const announcement = { ...base, hostVersion: "0.2.0-pre.12+build.8" };
  expect(parseNativeEvent(JSON.stringify(announcement))).toEqual(announcement);
});
