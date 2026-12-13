import { expect, test } from "bun:test";
import { parseNativeEvent } from "../src/host.ts";
import { type ApplicationMenu, spawnNativeHost } from "../src/index.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

const command = { type: "command", id: "save", label: "Save", shortcut: "Cmd+S" } as const;
const file = {
  label: "File",
  items: [
    command,
    { type: "separator" },
    { type: "command", id: "print", label: "Print", checked: true, disabled: true },
  ],
} as const;

function recording() {
  const lines: unknown[] = [];
  const channel = desktopChannel((line) => lines.push(JSON.parse(line)));
  return {
    ...channel,
    lines,
    result(id: number) {
      channel.receive({ type: "desktop", id, result: null });
    },
    click(revision: number, id: string) {
      channel.receive({ type: "applicationMenu", id, revision });
    },
  };
}

test("the menu flag is negotiated independently of desktop version 1", async () => {
  const protocol = { type: "protocol", nodeId: "root", desktop: 1, patches: 1 } as const;
  for (const value of [true, false, "true", 1, null]) {
    const parsed = parseNativeEvent(JSON.stringify({ ...protocol, applicationMenu: value }));
    expect(parsed).toEqual(value === true ? { ...protocol, applicationMenu: true } : protocol);
  }
  const { announce, services, lines } = recording();
  const pending = services.setApplicationMenu([file]);
  announce(1);
  await expect(pending).rejects.toMatchObject({ code: "unsupported" });
  expect(lines).toEqual([]);
});

test("only enabled menu commands from the last accepted revision can fire", async () => {
  const { announce, services, lines, result, click, receive, close } = recording();
  const seen: string[] = [];
  const stop = services.onApplicationMenu((id) => seen.push(id));
  const first = services.setApplicationMenu([file]);
  expect(lines).toEqual([]);
  announce(1, { applicationMenu: true });
  expect(lines).toEqual([
    {
      desktop: {
        id: 1,
        op: "setApplicationMenu",
        menus: [
          {
            label: "File",
            items: [
              { ...command, checked: false, disabled: false },
              file.items[1],
              { ...file.items[2], shortcut: "" },
            ],
          },
        ],
      },
    },
  ]);
  click(1, "save");
  result(1);
  click(1, "print");
  click(1, "save");
  click(1, "other");
  await first;
  expect(seen).toEqual(["save"]);

  const second = services.setApplicationMenu([]);
  const third = services.setApplicationMenu([file]);
  result(3);
  result(2);
  await Promise.all([second, third]);
  click(1, "save");
  click(3, "save");
  const rejected = services.setApplicationMenu([]);
  receive({ type: "desktop", id: 4, error: "failed" });
  await expect(rejected).rejects.toMatchObject({ code: "failed" });
  click(3, "save");
  const clear = services.setApplicationMenu([]);
  result(5);
  await clear;
  click(5, "save");
  const replace = services.setApplicationMenu([file]);
  result(6);
  await replace;
  stop();
  click(6, "save");
  services.onApplicationMenu((id) => seen.push(id));
  close();
  click(6, "save");
  expect(seen).toEqual(["save", "save", "save"]);
});

test("menu validation rejects malformed labels, duplicated shortcuts and duplicate IDs", async () => {
  const { announce, services, lines } = recording();
  announce(1, { applicationMenu: true });
  for (const input of [
    null,
    [file, file],
    Array(17).fill(file),
    [{ label: "File", items: [] }],
    [{ ...file, label: "a\nb" }],
    [{ ...file, label: "é".repeat(129) }],
    [file, { label: "Edit", items: [{ ...command, id: "other" }] }],
    ...[
      null,
      [],
      { type: "separator", id: "quit" },
      { ...command, id: "x y" },
      { ...command, disabled: 1 },
      { ...command, shortcut: "Cmd+\n" },
      { ...command, shortcut: "option+x" },
      { ...command, label: "" },
    ].map((item) => [{ label: "File", items: [item] }]),
  ]) {
    await expect(services.setApplicationMenu(input as ApplicationMenu[])).rejects.toMatchObject({
      code: "invalid",
    });
  }
  expect(lines).toEqual([]);
});

const binaryPath = process.env.MIRIN_METAL_TEST_HOST;
test.skipIf(!binaryPath || process.platform !== "darwin")(
  "a real macOS host replaces application menus, the status item and Dock progress",
  async () => {
    if (!binaryPath) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binaryPath, { deferred: true });
    const { desktop } = host;
    const exited = new Promise<void>((resolve) => host.onExit(() => resolve()));
    try {
      await desktop.setApplicationMenu([
        { label: "Editor", items: [{ type: "command", id: "quit", label: "Quit" }] },
        file,
      ]);
      await desktop.setApplicationMenu([file]);
      await desktop.setApplicationMenu([]);
      for (const icon of ["doc.text", "unknown-mirin-icon"]) {
        await desktop.setTray({ title: "Editor", icon });
      }
      await desktop.setTray(null);
      for (const value of [0, 0.5, 1, null]) await desktop.setProgress(value);
    } finally {
      host.close();
      await exited;
    }
  },
  20_000,
);
