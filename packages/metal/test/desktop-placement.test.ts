import { expect, test } from "bun:test";
import { parseNativeEvent } from "../src/host.ts";
import type { DesktopDisplayChange, DesktopWindowBounds } from "../src/index.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

const frame: DesktopWindowBounds = {
  displayId: 0,
  x: -10.25,
  y: 0,
  width: 800.5,
  height: 600,
};

function recording() {
  const lines: unknown[] = [];
  const channel = desktopChannel((line) => lines.push(JSON.parse(line)));
  return {
    ...channel,
    lines,
    reply(id: number, result: unknown): void {
      channel.receive({ type: "desktop", id, result });
    },
  };
}

test("window placement and desktop events require explicit host flags", async () => {
  const protocol = { type: "protocol", nodeId: "root", patches: 1, desktop: 1 } as const;
  for (const key of ["windowPlacement", "desktopEvents"]) {
    for (const flag of [true, false, "true", 1, null, {}]) {
      const record = { ...protocol, [key]: flag };
      expect(parseNativeEvent(JSON.stringify(record))).toEqual(flag === true ? record : protocol);
    }
  }
  for (const version of [1, undefined] as const) {
    const { announce, services, lines } = recording();
    const pending = services.windowBounds();
    announce(version, { desktopEvents: true, windowPlacement: version === undefined });
    await expect(pending).rejects.toMatchObject({ code: "unsupported" });
    await expect(services.setWindowBounds(frame)).rejects.toMatchObject({ code: "unsupported" });
    await expect(services.setAlwaysOnTop(true)).rejects.toMatchObject({ code: "unsupported" });
    expect(lines).toEqual([]);
  }
});

test("placement keeps a snapshot while queued and correlates each host reply", async () => {
  const { announce, services, lines, reply, receive } = recording();
  const queued = { ...frame };
  const move = services.setWindowBounds(queued);
  queued.x = Number.NaN;
  const position = services.windowBounds();
  const pin = services.setAlwaysOnTop(true);
  expect(lines).toEqual([]);
  announce(1, { windowPlacement: true });
  expect(lines).toEqual([
    { desktop: { id: 1, op: "setWindowBounds", bounds: frame } },
    { desktop: { id: 2, op: "windowBounds" } },
    { desktop: { id: 3, op: "setAlwaysOnTop", enabled: true } },
  ]);
  const actual = {
    displayId: Number.MAX_SAFE_INTEGER,
    x: -1_000_000,
    y: 1_000_000,
    width: 1,
    height: 16_384,
  };
  reply(2, actual);
  receive({ type: "desktop", id: 3, error: "unavailable" });
  reply(1, null);
  await expect(pin).rejects.toMatchObject({ code: "unavailable" });
  expect(await position).toEqual(actual);
  await expect(move).resolves.toBeUndefined();
  const unpin = services.setAlwaysOnTop(false);
  expect(lines[3]).toEqual({ desktop: { id: 4, op: "setAlwaysOnTop", enabled: false } });
  reply(4, false);
  await expect(unpin).rejects.toMatchObject({ code: "protocol" });
});

test("malformed frames are rejected in both directions", async () => {
  const { announce, services, lines, reply } = recording();
  announce(1, { windowPlacement: true });
  const invalid: unknown[] = [
    null,
    [],
    "frame",
    {},
    { ...frame, z: 1 },
    { ...frame, displayId: -1 },
    { ...frame, displayId: 1.5 },
    { ...frame, displayId: Number.MAX_SAFE_INTEGER + 1 },
    { ...frame, x: -1_000_001 },
    { ...frame, y: 1_000_001 },
    { ...frame, x: "0" },
    { ...frame, width: 0.99 },
    { ...frame, height: 16_385 },
    { ...frame, width: Number.NaN },
    { ...frame, height: Number.POSITIVE_INFINITY },
    { displayId: 0, x: 1, y: 2, width: 3 },
  ];
  for (const value of invalid)
    await expect(services.setWindowBounds(value as DesktopWindowBounds)).rejects.toMatchObject({
      code: "invalid",
    });
  // @ts-expect-error The JavaScript boundary must reject number flags.
  await expect(services.setAlwaysOnTop(1)).rejects.toMatchObject({ code: "invalid" });
  expect(lines).toEqual([]);
  for (const [index, value] of invalid.entries()) {
    const position = services.windowBounds();
    reply(index + 1, value);
    await expect(position).rejects.toMatchObject({ code: "protocol" });
  }
});

test("display and sleep events require desktop version 1 and the desktopEvents flag", () => {
  const { announce, services, receive, lines, close } = recording();
  const seen: Array<DesktopDisplayChange | string> = [];
  const stopDisplay = services.onDisplayChange((event) => seen.push(event));
  const stopSleep = services.onSystemSleep(() => seen.push("sleep"));
  const woke = (): void => {
    seen.push("wake");
  };
  const stopOne = services.onSystemWake(woke);
  services.onSystemWake(woke);
  const added: DesktopDisplayChange = { kind: "added", id: 0 };
  const emit = (): void => {
    expect(receive({ type: "displayChange", ...added })).toBe(true);
    expect(receive({ type: "systemSleep" })).toBe(true);
    expect(receive({ type: "systemWake" })).toBe(true);
  };
  emit();
  announce(undefined, { desktopEvents: true });
  emit();
  announce(1, { windowPlacement: true });
  emit();
  expect(seen).toEqual([]);
  announce(1, { desktopEvents: true });
  emit();
  const updated: DesktopDisplayChange = { kind: "changed", id: 42 };
  const removed: DesktopDisplayChange = { kind: "removed", id: Number.MAX_SAFE_INTEGER };
  receive({ type: "displayChange", ...updated });
  receive({ type: "displayChange", ...removed });
  expect(seen).toEqual([added, "sleep", "wake", "wake", updated, removed]);
  seen.length = 0;
  stopDisplay();
  stopSleep();
  stopOne();
  stopOne();
  emit();
  close();
  emit();
  expect(seen).toEqual(["wake"]);
  expect(lines).toEqual([]);
  expect(() => services.onSystemWake(woke)).toThrow("unavailable");
});

test("incomplete and unexpected desktop event payloads never reach listeners", () => {
  const { announce, receive, services } = recording();
  const seen: unknown[] = [];
  announce(1, { desktopEvents: true });
  services.onDisplayChange((event) => seen.push(event));
  services.onSystemSleep(() => seen.push("sleep"));
  services.onSystemWake(() => seen.push("wake"));
  for (const id of [
    undefined,
    null,
    "1",
    true,
    -1,
    1.5,
    Number.POSITIVE_INFINITY,
    Number.MAX_SAFE_INTEGER + 1,
  ])
    receive({ type: "displayChange", kind: "added", id });
  receive({ type: "displayChange", kind: "renamed", id: 1 });
  receive({ type: "displayChange", kind: "removed", id: 1, extra: true });
  receive({ type: "systemSleep", kind: "added" });
  receive({ type: "systemWake", id: 1 });
  expect(seen).toEqual([]);
});
