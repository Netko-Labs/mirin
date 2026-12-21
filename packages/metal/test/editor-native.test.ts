/** Opt in with MIRIN_METAL_TEST_HOST pointing to a real native host. */
import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadDocument } from "../demo/editor-file.ts";
import { openEditor } from "../demo/editor-window.tsx";
import { type Application, createApplication, type DesktopHostTransport } from "../src/index.ts";

const binaryPath = process.env.MIRIN_METAL_TEST_HOST;

function testApplication(binaryPath: string): Application {
  const app = createApplication({ binaryPath, appId: "dev.netko.mirin.test" });
  // Settle both windows even if the second one completely covers the first.
  return {
    ...app,
    open: (name, options) =>
      app.open(name, {
        ...options,
        env: { ...options?.env, MIRIN_METAL_CHECK: "1" },
      }),
  };
}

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
    const app = testApplication(binaryPath);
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

type Editor = ReturnType<typeof openEditor>;

function node(window: Editor, testID: string): string {
  const id = window.root.nodeId(testID);
  if (!id) throw new Error(`Missing editor control ${testID}`);
  return id;
}

async function paint(window: Editor): Promise<void> {
  await settle(window.host);
  await settle(window.host);
}

/** A frame can settle before React commits what its event asked for. */
async function shows(window: Editor, text: string): Promise<void> {
  const deadline = performance.now() + 4000;
  while (!window.root.lastTree()?.includes(text) && performance.now() < deadline)
    await Bun.sleep(1);
  expect(window.root.lastTree()).toContain(text);
}

async function ready(window: Editor): Promise<void> {
  await new Promise<void>((resolve) =>
    window.host.onEvent((event) => {
      if (event.type === "protocol") resolve();
    }),
  );
  await paint(window);
}

test.skipIf(!binaryPath)(
  "native editor opens two files, edits via menu and keyboard, saves and reopens independently",
  async () => {
    if (!binaryPath) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const dir = await mkdtemp(join(tmpdir(), "mirin-editor-native-"));
    const app = testApplication(binaryPath);
    try {
      const firstPath = join(dir, "first.txt");
      const secondPath = join(dir, "second.txt");
      await Bun.write(firstPath, "first original");
      await Bun.write(secondPath, "second original");
      const first = openEditor(app, "first", await loadDocument(firstPath), () => {});
      const second = openEditor(app, "second", await loadDocument(secondPath), () => {});
      await Promise.all([ready(first), ready(second)]);
      const id = node(first, "editor");
      const modifier = process.platform === "darwin" ? "cmd" : "ctrl";
      const key = async (stroke: string): Promise<void> => {
        first.host.simulate({ kind: "key", keystroke: `${modifier}-${stroke}` });
        await paint(first);
      };
      first.host.simulate({ kind: "focus", id });
      first.host.simulate({ kind: "settext", id, text: "edited here" });
      await paint(first);
      await shows(first, "edited here");
      await key("z");
      await shows(first, "first original");
      await key("shift-z");
      await shows(first, "edited here");
      first.host.simulate({ kind: "contextmenu", id: node(first, "editor-area") });
      await paint(first);
      await shows(first, "Undo");
      first.host.simulate({ kind: "click", id: node(first, "Undo") });
      await paint(first);
      await shows(first, "first original");
      await key("shift-z");
      await shows(first, "edited here");

      await key("s");
      await shows(first, '"Saved"');
      expect(first.root.lastTree()).not.toContain("Unsaved");
      expect(await Bun.file(firstPath).text()).toBe("edited here");
      expect(await Bun.file(secondPath).text()).toBe("second original");
      expect(second.root.lastTree()).toContain("second original");
      expect(await app.close("first")).toBe(true);
      const reopened = openEditor(app, "reopened", await loadDocument(firstPath), () => {});
      await ready(reopened);
      expect(reopened.root.lastTree()).toContain("edited here");
      expect(await app.quit()).toBe(true);
      expect(app.list()).toEqual([]);
    } finally {
      for (const name of app.list()) app.get(name)?.close();
      await rm(dir, { recursive: true, force: true });
    }
  },
  20_000,
);
