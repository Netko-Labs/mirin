/** Run with MIRIN_METAL_TEST_HOST on a Mac with a display. */
import { expect, test } from "bun:test";
import { useState } from "react";
import {
  render,
  spawnNativeHost,
  useWindowControlsOrigin,
  View,
  type WindowChrome,
} from "../src/index.ts";

const binary = process.env.MIRIN_METAL_TEST_HOST;
const destination = { x: 340, y: 19 };

test.skipIf(!binary || process.platform !== "darwin")(
  "a unified window with right-side buttons can be focused again after minimizing",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binary, { titleBar: "unified", width: 500, height: 300 });
    let placed = false;
    let visible = true;
    host.onEvent((event) => {
      if (event.type === "chrome" && event.controls?.x === destination.x) placed = true;
      if (event.type === "visibility") visible = event.visible;
    });
    async function until(ready: () => boolean): Promise<void> {
      const end = performance.now() + 3000;
      while (!ready() && performance.now() < end) await Bun.sleep(20);
      expect(ready()).toBe(true);
    }
    const root = render(<Toolbar />, host);
    try {
      await until(() => placed && visible);
      await host.desktop.minimize();
      await until(() => !visible);
      await host.desktop.focus();
      await until(() => visible);
    } finally {
      root.unmount();
      host.close();
    }
  },
  12_000,
);

function Toolbar() {
  const [placed, setPlaced] = useState(true);
  useWindowControlsOrigin(placed ? destination : null);
  return <View style={{ flex: 1 }} onPress={() => setPlaced(false)} />;
}

test.skipIf(!binary || process.platform !== "darwin")(
  "a unified AppKit window reports, moves and restores its native buttons",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binary, {
      titleBar: "unified",
      width: 500,
      height: 300,
      env: { MIRIN_METAL_CHECK: "1" },
    });
    const events: WindowChrome[] = [];
    host.onEvent((event) => {
      if (event.type === "chrome" && event.controls) events.push(event);
    });
    async function next() {
      const deadline = performance.now() + 3000;
      while (!events.length && performance.now() < deadline) await Bun.sleep(20);
      const event = events.shift();
      expect(event).toMatchObject({ titleBar: "unified", movable: true });
      if (!event?.controls) throw new Error("No native control bounds");
      return event.controls;
    }
    const root = render(<Toolbar />, host);
    try {
      const home = await next();
      expect(home.width).toBeGreaterThan(home.height);
      expect(home.height).toBeGreaterThan(0);
      expect(await next()).toEqual({ ...home, ...destination });
      host.simulate({ kind: "down", x: 160, y: 120 });
      host.simulate({ kind: "up" });
      expect(await next()).toEqual(home);
    } finally {
      root.unmount();
      host.close();
    }
  },
  12_000,
);

test.skipIf(!binary || process.platform !== "darwin")(
  "AppKit honors the initial and updated content minimum during a driver resize",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binary, {
      titleBar: "unified",
      width: 620,
      height: 440,
      minWidth: 480,
      minHeight: 370,
      env: { MIRIN_METAL_CHECK: "1" },
    });
    let current = "";
    const root = render(
      <View
        style={{ flex: 1 }}
        onLayout={({ width, height }) => {
          current = `${width}x${height}`;
        }}
      />,
      host,
    );
    async function waitFor(expected: string) {
      const deadline = performance.now() + 3000;
      while (current !== expected && performance.now() < deadline) await Bun.sleep(20);
      expect(current).toBe(expected);
    }
    try {
      await waitFor("620x440");
      host.setSize(360, 290);
      await waitFor("480x370");
      host.setMinSize(400, 300);
      host.setSize(360, 310);
      await waitFor("400x310");
    } finally {
      root.unmount();
      host.close();
    }
  },
  12_000,
);

// The stdin pipe stays open. A normal single-window host must report the
// native close by exiting, even when the driver has no more updates.
test.skipIf(process.platform !== "darwin" || !binary || process.env.MIRIN_METAL_TEST_AX !== "1")(
  "the last AppKit close ends its host without a driver shutdown",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const env: typeof process.env = { ...process.env, MIRIN_METAL_TITLEBAR: "unified" };
    delete env.MIRIN_METAL_DEFERRED;
    delete env.MIRIN_METAL_CLOSE;
    const child = Bun.spawn([binary], {
      env,
      stdin: "pipe",
      stdout: "ignore",
      stderr: "pipe",
    });
    try {
      const errors = new Response(child.stderr).text();
      child.stdin.write('{"type":"view","props":{"id":"root"}}\n');
      await child.stdin.flush();
      const request = Bun.spawn([
        "swift",
        `${import.meta.dir}/fixtures/close-macos.swift`,
        String(child.pid),
      ]);
      expect(await request.exited).toBe(0);
      expect(await Promise.race([child.exited, Bun.sleep(3000)])).toBe(0);
      expect(await errors).not.toContain("handling active status change for window");
    } finally {
      if (child.exitCode === null) child.kill();
      await child.exited;
    }
  },
  15_000,
);
