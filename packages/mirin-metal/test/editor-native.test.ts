/** Opt in with MIRIN_METAL_TEST_HOST pointing to a real native host. */
import { expect, test } from "bun:test";
import { openEditor } from "../demo/editor-window.tsx";
import { createApplication, type DesktopHostTransport } from "../src/index.ts";

const binaryPath = process.env.MIRIN_METAL_TEST_HOST;

function settle(host: DesktopHostTransport): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    host.onEvent((event) => {
      if (event.type === "settled") {
        if (event.quiet) resolve();
        else reject(new Error("Frame did not settle"));
      }
    });
    host.onExit(() => reject(new Error("Host exited before settle")));
    host.simulate({ kind: "settle" });
  });
}

test.skipIf(!binaryPath)(
  "real editor keeps both windows open on quit veto and routes display and power replies",
  async () => {
    if (!binaryPath) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const app = createApplication({ binaryPath, appId: "dev.netko.mirin.test" });
    const first = openEditor(app, "one", { text: "" }, () => {});
    const second = openEditor(app, "two", { text: "" }, () => {});
    try {
      // Wait for the handshake and the first React tree before driving a field.
      for (const host of [first.host, second.host]) {
        await new Promise<void>((resolve) =>
          host.onEvent((event) => {
            if (event.type === "protocol") resolve();
          }),
        );
      }
      await Promise.all([settle(first.host), settle(second.host)]);
      const [displays, mode] = await Promise.all([
        first.host.desktop.displays(),
        second.host.desktop.powerMode(),
      ]);
      expect(displays.length).toBeGreaterThan(0);
      expect(["unknown", "balanced", "highPower", "lowPower"]).toContain(mode);
      const editor = second.root.nodeId("editor");
      if (!editor) throw new Error("Missing editor");
      const toggle = second.root.nodeId("Read only");
      if (!toggle) throw new Error("Missing read-only control");
      second.host.simulate({ kind: "click", id: toggle });
      await settle(second.host);
      await settle(second.host);
      expect(second.root.lastTree()).toContain('"readOnly":true');
      second.host.simulate({ kind: "settext", id: editor, text: "Blocked edit" });
      await settle(second.host);
      await settle(second.host);
      expect(second.root.lastTree()).not.toContain("Blocked edit");
      second.host.simulate({ kind: "click", id: toggle });
      await settle(second.host);
      await settle(second.host);
      second.host.simulate({ kind: "settext", id: editor, text: "A draft" });
      await settle(second.host);
      await settle(second.host);
      expect(second.root.lastTree()).toContain("A draft");
      expect(first.root.lastTree()).not.toContain("A draft");
      expect(await app.quit()).toBe(false);
      expect(app.list()).toEqual(["one", "two"]);
      expect(await app.close("one")).toBe(true);
      await settle(second.host);
      expect(second.root.nodeId("Discard and close")).toBeDefined();
      expect(await second.host.desktop.displays()).toHaveLength(displays.length);
      second.host.simulate({ kind: "settext", id: editor, text: "" });
      await settle(second.host);
      await settle(second.host);
      expect(await app.quit()).toBe(true);
      expect(app.list()).toEqual([]);
    } finally {
      for (const name of app.list()) app.get(name)?.close();
    }
  },
  20_000,
);
