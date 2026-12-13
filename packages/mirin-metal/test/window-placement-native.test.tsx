/** Exercise real platform windows with MIRIN_METAL_TEST_HOST. */
import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { editorPlacement } from "../demo/editor-placement.ts";
import { openEditor } from "../demo/editor-window.tsx";
import {
  createApplication,
  DesktopError,
  type DesktopServices,
  type DesktopWindowBounds,
  render,
  spawnNativeHost,
  Text,
} from "../src/index.ts";

const binaryPath = process.env.MIRIN_METAL_TEST_HOST;
const title = `Mirin placement test ${process.pid}`;
const managedX11 = process.platform === "linux" && process.env.MIRIN_REQUIRE_WM === "1";

/** Check what the X11 window manager applied, independently of the host reply. */
async function checkState(flag: string, expected: boolean): Promise<void> {
  const deadline = performance.now() + 3000;
  let state = "";
  do {
    await Bun.sleep(20);
    const result = Bun.spawnSync(["xprop", "-name", title, "_NET_WM_STATE"]);
    state = result.stdout.toString();
    if (
      result.exitCode === 0 &&
      state.includes("_NET_WM_STATE") &&
      state.includes(flag) === expected
    )
      return;
  } while (performance.now() < deadline);
  throw new Error(`Expected ${flag}=${expected}, received ${state}`);
}

async function verifyFrame(desktop: DesktopServices, expected: DesktopWindowBounds): Promise<void> {
  // Window managers can apply a ConfigureRequest after acknowledging it.
  const deadline = performance.now() + 3000;
  let actual: DesktopWindowBounds;
  do {
    actual = await desktop.windowBounds();
    if (
      actual.displayId === expected.displayId &&
      (["x", "y", "width", "height"] as const).every((k) => Math.abs(actual[k] - expected[k]) <= 1)
    )
      break;
    await Bun.sleep(20);
  } while (performance.now() < deadline);
  expect(actual.displayId).toBe(expected.displayId);
  for (const key of ["x", "y", "width", "height"] as const)
    expect(Math.abs(actual[key] - expected[key])).toBeLessThanOrEqual(1);
}

test.skipIf(!binaryPath)(
  "move, pin, fit a stale display placement and restore the window",
  async () => {
    if (!binaryPath) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binaryPath, { title, width: 470, height: 315 });
    const { desktop } = host;
    const ready = new Promise<void>((resolve, reject) => {
      host.onEvent((event) => {
        if (event.type === "protocol") {
          if (!event.windowPlacement || !event.desktopEvents)
            reject(new Error("Missing window negotiation"));
          else host.simulate({ kind: "settle" });
        }
        if (event.type === "settled" && event.quiet) resolve();
      });
      host.onExit(() => reject(new Error("Host exited before first frame")));
    });
    const root = render(<Text>Window placement</Text>, host);
    try {
      await ready;
      const displays = await desktop.displays();
      let original: DesktopWindowBounds;
      try {
        original = await desktop.windowBounds();
      } catch (error) {
        if (
          !(
            process.platform === "linux" &&
            process.env.WAYLAND_DISPLAY &&
            error instanceof DesktopError &&
            error.code === "unsupported"
          )
        )
          throw error;
        await expect(desktop.setAlwaysOnTop(true)).rejects.toMatchObject({ code: "unsupported" });
        return;
      }
      const display = displays.find((item) => item.id === original.displayId);
      if (!display) throw new Error("Window has no display");
      const left = display.workArea.x - display.x;
      const top = display.workArea.y - display.y;
      const target = { ...original, x: left + 55, y: top + 61, width: 432, height: 302 };
      await desktop.setWindowBounds(target);
      await verifyFrame(desktop, target);
      try {
        await desktop.setAlwaysOnTop(true);
        if (managedX11) await checkState("_NET_WM_STATE_ABOVE", true);
        await desktop.setAlwaysOnTop(false);
        if (managedX11) await checkState("_NET_WM_STATE_ABOVE", false);
      } catch (error) {
        // An X server without an EWMH manager has no stacking policy.
        if (
          process.platform !== "linux" ||
          process.env.MIRIN_REQUIRE_WM === "1" ||
          !(error instanceof DesktopError && error.code === "unsupported")
        )
          throw error;
      }
      await verifyFrame(desktop, target);
      await desktop.setWindowBounds({
        ...target,
        displayId: Number.MAX_SAFE_INTEGER,
        x: -5000,
        y: -5000,
      });
      await verifyFrame(desktop, { ...target, x: left, y: top });
      await desktop.setWindowBounds(original);
      await verifyFrame(desktop, original);
      if (managedX11) {
        await desktop.toggleZoom();
        await checkState("_NET_WM_STATE_MAXIMIZED_VERT", true);
        await desktop.toggleFullScreen();
        await checkState("_NET_WM_STATE_FULLSCREEN", true);
        await expect(desktop.setWindowBounds(target)).rejects.toMatchObject({
          code: "unavailable",
        });
        await desktop.toggleFullScreen();
        await checkState("_NET_WM_STATE_FULLSCREEN", false);
        await desktop.toggleZoom();
        await checkState("_NET_WM_STATE_MAXIMIZED_VERT", false);
        await verifyFrame(desktop, original);
      }
    } finally {
      root.unmount();
      host.close();
    }
  },
  20_000,
);

test.skipIf(!binaryPath || (process.platform === "linux" && !!process.env.WAYLAND_DISPLAY))(
  "the editor remembers a frame across host exits and can forget it",
  async () => {
    if (!binaryPath) throw new Error("Missing host");
    const dir = await mkdtemp(join(tmpdir(), "metal-editor-placement-"));
    const app = createApplication({ binaryPath });
    const open = () =>
      openEditor(app, "draft", { text: "Private text" }, () => {}, editorPlacement(dir, 1));
    async function until(condition: () => boolean): Promise<void> {
      const deadline = performance.now() + 4000;
      while (!condition() && performance.now() < deadline) await Bun.sleep(15);
      expect(condition()).toBe(true);
    }
    async function click(window: ReturnType<typeof open>, name: string): Promise<void> {
      await until(() => !!window.root.nodeId(name));
      const id = window.root.nodeId(name);
      if (!id) throw new Error("Missing button");
      window.host.simulate({ kind: "click", id });
    }
    try {
      const first = open();
      await new Promise<void>((resolve, reject) => {
        first.host.onEvent((event) => {
          if (event.type === "frame") resolve();
        });
        first.host.onExit(() => reject(new Error("Host closed before the first frame")));
      });
      const desktop = first.host.desktop;
      const original = await desktop.windowBounds();
      const display = (await desktop.displays()).find((d) => d.id === original.displayId);
      if (!display) throw new Error("Missing display");
      const frame = {
        ...original,
        x: display.workArea.x - display.x + 51,
        y: display.workArea.y - display.y + 53,
        width: 690,
        height: 401,
      };
      await desktop.setWindowBounds(frame);
      await verifyFrame(desktop, frame);
      await click(first, "Window");
      await click(first, "Remember");
      await until(() => !!first.root.lastTree()?.includes("Saved window position"));
      const preference = Bun.file(join(dir, "window-1.json"));
      expect(await preference.json()).toEqual(await desktop.windowBounds());
      expect(await app.close("draft")).toBe(true);
      const second = open();
      await until(() => !!second.root.lastTree()?.includes("Restored window position"));
      await verifyFrame(second.host.desktop, frame);
      await click(second, "Window");
      await click(second, "Forget");
      await until(() => !!second.root.lastTree()?.includes("Cleared saved position"));
      expect(await preference.exists()).toBe(false);
      expect(await app.quit()).toBe(true);
    } finally {
      app.get("draft")?.close();
      await rm(dir, { recursive: true, force: true });
    }
  },
  25_000,
);
