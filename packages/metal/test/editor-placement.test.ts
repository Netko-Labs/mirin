import { expect, test } from "bun:test";
import { mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { editorPlacement } from "../demo/editor-placement.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

const frame = { displayId: 0, x: -57.5, y: 0, width: 700, height: 400 };

test("window preferences are isolated by opening order and invalid data never reaches the host", async () => {
  const dir = await mkdtemp(join(tmpdir(), "editor-window-"));
  try {
    const sent: unknown[] = [];
    const channel = desktopChannel((line) => sent.push(JSON.parse(line)));
    channel.announce(1, { windowPlacement: true });
    const desktop = channel.services;
    const preference = editorPlacement(dir, 1);
    for (const n of [0, -1, Number.NaN, 1.2, Number.MAX_VALUE]) {
      expect(() => editorPlacement(dir, n)).toThrow();
    }
    expect(await preference.restore(desktop)).toBe(false);
    const saved = join(dir, "window-1.json");
    for (const invalid of [
      "bad json",
      "null",
      " ".repeat(2048),
      "[]",
      JSON.stringify({ ...frame, op: "openPath" }),
      JSON.stringify({ ...frame, displayId: "other" }),
      JSON.stringify({ ...frame, x: 1_000_001 }),
    ]) {
      await writeFile(saved, invalid);
      await expect(preference.restore(desktop)).rejects.toThrow();
    }
    expect(sent).toEqual([]);
    await writeFile(saved, JSON.stringify(frame));
    expect(await editorPlacement(dir, 2).restore(desktop)).toBe(false);
    const applied = preference.restore(desktop);
    const deadline = performance.now() + 2000;
    while (!sent.length && performance.now() < deadline) await Bun.sleep(5);
    expect(sent).toEqual([{ desktop: { id: 1, op: "setWindowBounds", bounds: frame } }]);
    channel.receive({ type: "desktop", id: 1, result: null });
    expect(await applied).toBe(true);
    await preference.forget();
    await preference.forget();
    expect(await preference.restore(desktop)).toBe(false);
    channel.close();
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test.skipIf(process.platform === "win32")("saved frames never follow a symbolic link", async () => {
  const dir = await mkdtemp(join(tmpdir(), "editor-placement-link-"));
  try {
    const target = join(dir, "original");
    await writeFile(target, JSON.stringify(frame));
    await symlink(target, join(dir, "window-1.json"));
    const channel = desktopChannel(() => {
      throw new Error("Unexpected command");
    });
    await expect(editorPlacement(dir, 1).restore(channel.services)).rejects.toThrow("read");
    expect(await Bun.file(target).json()).toEqual(frame);
    channel.close();
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
