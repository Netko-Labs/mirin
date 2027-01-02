/** Copy and validate the whole menu before a single command reaches the host. */
import type { ApplicationMenuItem } from "../desktop.ts";
import { isRecord, isText } from "./desktop-wire.ts";

export interface MenuGroup {
  label: string;
  items: Required<ApplicationMenuItem>[];
}

export function idIsValid(value: unknown): value is string {
  return typeof value === "string" && /^[A-Za-z0-9_-]{1,64}$/.test(value);
}

export function labelIsValid(value: unknown): value is string {
  return (
    isText(value) &&
    !!value.trim() &&
    !/\p{Cc}/u.test(value) &&
    new TextEncoder().encode(value).length <= 256
  );
}

export function parseMenus(input: unknown): { menus: MenuGroup[]; enabled: Set<string> } | null {
  if (!Array.isArray(input) || input.length > 16) return null;
  const ids = new Set<string>();
  const enabled = new Set<string>();
  const shortcuts = new Set<string>();
  const menus: MenuGroup[] = [];
  for (const group of input) {
    if (!isRecord(group) || !labelIsValid(group.label)) return null;
    const { label, items: entries } = group;
    if (!Array.isArray(entries) || entries.length < 1 || entries.length > 64) return null;
    const items: MenuGroup["items"] = [];
    for (const entry of entries) {
      if (!isRecord(entry)) return null;
      if (entry.type === "separator" && Object.keys(entry).length === 1) {
        items.push({ type: "separator" });
        continue;
      }
      const { type, id, label, shortcut, checked = false, disabled = false } = entry;
      if (
        type !== "command" ||
        !idIsValid(id) ||
        ids.has(id) ||
        !labelIsValid(label) ||
        typeof checked !== "boolean" ||
        typeof disabled !== "boolean"
      )
        return null;
      if (shortcut !== undefined) {
        if (
          typeof shortcut !== "string" ||
          !/^Cmd\+(Shift\+)?[A-Z0-9]$/.test(shortcut) ||
          shortcuts.has(shortcut)
        )
          return null;
        shortcuts.add(shortcut);
      }
      ids.add(id);
      if (!disabled) enabled.add(id);
      items.push({ type, id, label, checked, disabled, shortcut: shortcut ?? "" });
    }
    menus.push({ label, items });
  }
  return { menus, enabled };
}
