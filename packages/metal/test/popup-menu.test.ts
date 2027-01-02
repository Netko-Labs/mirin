import { expect, test } from "bun:test";
import type { PopupMenuItem } from "../src/index.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

const copy = { type: "command", id: "copy", label: "Copy", shortcut: "Cmd+C" } as const;
const rows: PopupMenuItem[] = [
  { type: "header", label: "Link" },
  copy,
  { type: "separator" },
  {
    type: "submenu",
    label: "Open in",
    items: [{ type: "command", id: "work", label: "Work", checked: true }],
  },
];
const AT = { x: 40, y: 12.5 };

function recording() {
  const lines: { desktop: Record<string, unknown> }[] = [];
  const channel = desktopChannel((line) => lines.push(JSON.parse(line)));
  const reply = (id: number, result: unknown) => channel.receive({ type: "desktop", id, result });
  return { ...channel, lines, reply };
}

test("an older host refuses a menu without hearing of it", async () => {
  const { announce, services, lines } = recording();
  const menu = services.popupMenu([copy], AT);
  announce(1, { applicationMenu: true });
  await expect(menu.chosen).rejects.toMatchObject({ code: "unsupported" });
  expect(lines).toEqual([]);
});

test("a menu sends whole rows and answers with the chosen id, or none", async () => {
  const { announce, services, lines, reply } = recording();
  announce(1, { popupMenu: true });
  const menu = services.popupMenu(rows, AT);
  expect(lines[0]?.desktop).toEqual({
    id: 1,
    op: "popupMenu",
    menu: 1,
    at: AT,
    items: [
      rows[0],
      { ...copy, checked: false, disabled: false },
      rows[2],
      {
        type: "submenu",
        label: "Open in",
        disabled: false,
        items: [
          {
            type: "command",
            id: "work",
            label: "Work",
            shortcut: "",
            checked: true,
            disabled: false,
          },
        ],
      },
    ],
  });
  reply(1, "work");
  expect(await menu.chosen).toBe("work");
  const closed = services.popupMenu([copy], AT);
  reply(2, null);
  expect(await closed.chosen).toBeNull();
  const other = services.popupMenu([copy], AT);
  reply(3, "work");
  await expect(other.chosen).rejects.toMatchObject({ code: "protocol" });
});

test("an update and a close name their menu, and a new row can be chosen", async () => {
  const { announce, services, lines, reply } = recording();
  announce(1, { popupMenu: true });
  const menu = services.popupMenu([copy], AT);
  const updated = menu.update([{ type: "command", id: "fix", label: "misspelled" }]);
  const closed = menu.close();
  expect(lines.slice(1).map(({ desktop }) => [desktop.op, desktop.menu])).toEqual([
    ["updatePopupMenu", 1],
    ["closePopupMenu", 1],
  ]);
  reply(2, null);
  reply(3, null);
  await Promise.all([updated, closed]);
  reply(1, "fix");
  expect(await menu.chosen).toBe("fix");
});

test("rows the host would refuse never reach it", async () => {
  const { announce, services, lines } = recording();
  announce(1, { popupMenu: true });
  const nest = (depth: number): PopupMenuItem =>
    depth === 1 ? copy : { type: "submenu", label: "More", items: [nest(depth - 1)] };
  const refused: PopupMenuItem[][] = [
    [],
    [copy, copy],
    [{ ...copy, label: "two\nlines" }],
    [{ ...copy, id: "a b" }],
    [{ ...copy, shortcut: "Shift+Cmd+C" }],
    [{ ...copy, shortcut: "Cmd+c" }],
    [{ type: "submenu", label: "Empty", items: [] }],
    [nest(5)],
  ];
  for (const items of refused)
    await expect(services.popupMenu(items, AT).chosen).rejects.toMatchObject({ code: "invalid" });
  const nowhere = services.popupMenu([copy], { x: Number.NaN, y: 0 });
  await expect(nowhere.chosen).rejects.toMatchObject({ code: "invalid" });
  expect(lines).toEqual([]);
  services.popupMenu([nest(4)], AT).chosen.catch(() => {});
  expect(lines).toHaveLength(1);
});
