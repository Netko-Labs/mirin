/** Native menus at a point of the window. Each has a name, so a late update or close never reaches the next one. */
import {
  DesktopError,
  type DesktopServices,
  type PopupMenu,
  type PopupMenuItem,
} from "../desktop.ts";
import { idIsValid, labelIsValid } from "./desktop-menu.ts";
import { type DesktopRequest, invalid, isRecord } from "./desktop-wire.ts";

/** An item as the host reads it: every field there. */
export type PopupRow =
  | Exclude<PopupMenuItem, { type: "command" | "submenu" }>
  | Required<Extract<PopupMenuItem, { type: "command" }>>
  | { type: "submenu"; label: string; disabled: boolean; items: PopupRow[] };

export type PopupMenuCommand =
  | { op: "popupMenu"; menu: number; items: PopupRow[]; at: { x: number; y: number } }
  | { op: "updatePopupMenu"; menu: number; items: PopupRow[] }
  | { op: "closePopupMenu"; menu: number };

const MAX_ROWS = 512;
const MAX_DEPTH = 4;
const SHORTCUT = /^(Cmd\+)?(Ctrl\+)?(Alt\+)?(Shift\+)?[!-`{-~]$/;
const MAX_PLACE = 16_384;

/** A validated copy of the rows with every field the host expects, and the ids that can be chosen. */
export function parsePopupRows(input: unknown): { rows: PopupRow[]; ids: Set<string> } | null {
  const ids = new Set<string>();
  let left = MAX_ROWS;
  const parse = (items: unknown, depth: number): PopupRow[] | null => {
    if (!Array.isArray(items) || items.length === 0 || depth === 0) return null;
    left -= items.length;
    if (left < 0) return null;
    const rows: PopupRow[] = [];
    for (const item of items) {
      if (!isRecord(item)) return null;
      const { type, id, label, shortcut = "", checked = false, disabled = false } = item;
      if (type === "separator") {
        rows.push({ type });
        continue;
      }
      if (!labelIsValid(label) || typeof disabled !== "boolean") return null;
      if (type === "header") rows.push({ type, label });
      else if (type === "submenu") {
        const nested = parse(item.items, depth - 1);
        if (!nested) return null;
        rows.push({ type, label, disabled, items: nested });
      } else {
        if (type !== "command" || !idIsValid(id) || ids.has(id)) return null;
        if (typeof checked !== "boolean" || typeof shortcut !== "string") return null;
        if (shortcut !== "" && !SHORTCUT.test(shortcut)) return null;
        ids.add(id);
        rows.push({ type, id, label, shortcut, checked, disabled });
      }
    }
    return rows;
  };
  const rows = parse(input, MAX_DEPTH);
  return rows && { rows, ids };
}

export function popupMenuServices(request: DesktopRequest): Pick<DesktopServices, "popupMenu"> {
  let last = 0;
  const acknowledge = async (command: PopupMenuCommand): Promise<void> => {
    await request(command, (result) => result === null);
  };
  return {
    popupMenu(items, { x, y }): PopupMenu {
      const parsed = parsePopupRows(items);
      const isPlace = [x, y].every((n) => Number.isFinite(n) && Math.abs(n) <= MAX_PLACE);
      if (!parsed || !isPlace) {
        return {
          chosen: invalid(),
          update: () => Promise.reject(new DesktopError("invalid")),
          close: () => Promise.resolve(),
        };
      }
      last += 1;
      const menu = last;
      // An id any of its rows had: an update can cross a choice.
      const known = parsed.ids;
      return {
        chosen: request(
          { op: "popupMenu", menu, items: parsed.rows, at: { x, y } },
          (value): value is string | null =>
            value === null || (typeof value === "string" && known.has(value)),
        ),
        update(next) {
          const rows = parsePopupRows(next);
          if (!rows) return invalid();
          for (const id of rows.ids) known.add(id);
          return acknowledge({ op: "updatePopupMenu", menu, items: rows.rows });
        },
        close: () => acknowledge({ op: "closePopupMenu", menu }),
      };
    },
  };
}
