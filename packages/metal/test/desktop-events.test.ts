import { expect, test } from "bun:test";

import { desktopChannel } from "../src/lib/desktop-channel.ts";

function recording() {
  const lines: unknown[] = [];
  const channel = desktopChannel(async (line) => {
    lines.push(JSON.parse(line));
  });
  channel.announce(1);
  return {
    ...channel,
    lines,
    result(id: number, result: unknown): void {
      channel.receive({ type: "desktop", id, result });
    },
  };
}

const tray = { title: "Editor", icon: "text-editor" };
const activate = { type: "tray", action: "activate" };
const show = { id: "show", description: "Show the editor", trigger: "CTRL+e" };
const hide = { id: "hide", description: "Hide the editor" };
const shown = { id: "show", trigger: "Ctrl + E" };
const hidden = { id: "hide", trigger: "" };

test("tray activation follows the acknowledged entry and listener lifetimes", async () => {
  const { lines, services, result, receive, close } = recording();
  let count = 0;
  const off = services.onTray(() => {
    count++;
  });
  const install = services.setTray(tray);
  expect(lines).toEqual([
    { desktop: { id: 1, op: "setTray", tray: { ...tray, tooltip: tray.title } } },
  ]);
  receive(activate);
  expect(count).toBe(0);
  result(1, null);
  // A host may deliver an event and its registration reply in one stdout chunk.
  receive(activate);
  await install;
  expect(count).toBe(1);
  receive({ type: "tray", action: "unknown" });
  expect(count).toBe(1);

  const update = services.setTray({ ...tray, tooltip: "Updated" });
  const remove = services.setTray(null);
  result(3, null);
  result(2, null);
  await Promise.all([update, remove]);
  expect(lines[2]).toEqual({ desktop: { id: 3, op: "setTray", tray: null } });
  receive(activate);
  expect(count).toBe(1);

  const replace = services.setTray(tray);
  result(4, null);
  await replace;
  off();
  off();
  receive(activate);
  expect(count).toBe(1);
  services.onTray(() => {
    count++;
  });
  close();
  receive(activate);
  expect(count).toBe(1);
});

test("invalid icon paths, titles and tooltips never reach the host", async () => {
  const { services, lines } = recording();
  for (const bad of [
    { icon: "/tmp/app" },
    { icon: "a/b" },
    { icon: ".." },
    { icon: "bad icon" },
    { icon: "a".repeat(129) },
    { title: "" },
    { tooltip: "NUL\0" },
  ]) {
    await expect(services.setTray({ ...tray, ...bad })).rejects.toMatchObject({ code: "invalid" });
  }
  expect(lines).toHaveLength(0);
});

test("shortcut events are limited to active binding IDs, including partial grants", async () => {
  const { services, lines, result, receive } = recording();
  const ids: string[] = [];
  const off = services.onGlobalShortcut((id) => {
    ids.push(id);
  });
  const register = services.setGlobalShortcuts([show, hide]);
  expect(lines).toEqual([
    { desktop: { id: 1, op: "setGlobalShortcuts", shortcuts: [show, hide] } },
  ]);
  result(1, [shown]);
  receive({ type: "globalShortcut", id: "show" });
  receive({ type: "globalShortcut", id: "hide" });
  receive({ type: "globalShortcut", id: 12 });
  expect(await register).toEqual([shown]);
  expect(ids).toEqual(["show"]);
  const update = services.setGlobalShortcuts([hide]);
  result(2, [hidden]);
  expect(await update).toEqual([hidden]);
  receive({ type: "globalShortcut", id: "show" });
  receive({ type: "globalShortcut", id: "hide" });
  expect(ids).toEqual(["show", "hide"]);
  off();
  receive({ type: "globalShortcut", id: "hide" });
  expect(ids).toEqual(["show", "hide"]);
});

test("a stale registration cannot re-enable shortcuts after removal", async () => {
  const { services, result, receive } = recording();
  const ids: string[] = [];
  services.onGlobalShortcut((id) => {
    ids.push(id);
  });
  const register = services.setGlobalShortcuts([show]);
  const remove = services.setGlobalShortcuts([]);
  result(2, []);
  result(1, [shown]);
  await Promise.all([remove, register]);
  receive({ type: "globalShortcut", id: "show" });
  expect(ids).toEqual([]);
});

test("registration rejects malformed options and mismatched grants", async () => {
  const { services, result, lines } = recording();
  for (const bad of [
    [show, show],
    [{ ...show, id: "bad id" }],
    [{ ...show, id: "x".repeat(65) }],
    [{ ...show, description: "\t" }],
    [{ ...show, trigger: "\n" }],
    Array.from({ length: 65 }, (_, i) => ({ ...show, id: String(i) })),
  ]) {
    await expect(services.setGlobalShortcuts(bad)).rejects.toMatchObject({ code: "invalid" });
  }
  expect(lines).toEqual([]);
  let id = 0;
  for (const grant of [
    [shown, shown],
    [{ id: "other", trigger: "X" }],
    [{ id: "show", trigger: null }],
    null,
  ]) {
    const register = services.setGlobalShortcuts([show, hide]);
    result(++id, grant);
    await expect(register).rejects.toMatchObject({ code: "protocol" });
  }
});

test("taskbar progress permits endpoints and clears explicitly", async () => {
  const { services, result, lines } = recording();
  for (const bad of [-0.001, 1.001, Number.NaN, Number.POSITIVE_INFINITY]) {
    await expect(services.setProgress(bad)).rejects.toMatchObject({ code: "invalid" });
  }
  const values = [0, 0.25, 1, null];
  for (const [index, value] of values.entries()) {
    const progress = services.setProgress(value);
    expect(lines[index]).toEqual({ desktop: { op: "setProgress", value, id: index + 1 } });
    result(index + 1, null);
    await progress;
  }
});

test("screenshot replies distinguish cancellation, absolute paths and invalid grants", async () => {
  const { services, result, lines } = recording();
  const path = process.platform === "win32" ? "C:\\capture.png" : "/tmp/capture.png";
  const ok = services.captureScreenshot();
  const cancelled = services.captureScreenshot();
  const bad = services.captureScreenshot();
  expect(lines[0]).toEqual({ desktop: { op: "captureScreenshot", id: 1 } });
  result(1, path);
  result(2, null);
  result(3, "relative.png");
  await expect(bad).rejects.toMatchObject({ code: "protocol" });
  expect(await ok).toBe(path);
  expect(await cancelled).toBeNull();
});
