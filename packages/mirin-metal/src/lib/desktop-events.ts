/** Host-scoped native menu, tray and global shortcut subscriptions. */
import { type BoundShortcut, DesktopError, type GlobalShortcut } from "../desktop.ts";
import { parseMenus } from "./desktop-menu.ts";
import {
  type DesktopRequest,
  type EventServices,
  invalid,
  isRecord,
  isText,
} from "./desktop-wire.ts";
import { tell } from "./transport-listeners.ts";

interface DesktopEvents {
  services: EventServices;
  receive(record: Record<string, unknown>): boolean;
  close(): void;
}

function isLabel(value: unknown): value is string {
  return isText(value) && value.trim() !== "" && !/\p{Cc}/u.test(value);
}

function parseShortcuts(entries: readonly unknown[]): GlobalShortcut[] | null {
  if (!Array.isArray(entries) || entries.length > 64) return null;
  const seen = new Set<string>();
  const shortcuts: GlobalShortcut[] = [];
  for (const entry of entries) {
    if (!isRecord(entry)) return null;
    const { id, description, trigger } = entry;
    if (typeof id !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(id) || seen.has(id)) return null;
    if (!isLabel(description) || (trigger !== undefined && !isLabel(trigger))) return null;
    seen.add(id);
    shortcuts.push(trigger === undefined ? { id, description } : { id, description, trigger });
  }
  return shortcuts;
}

function boundTo(shortcuts: GlobalShortcut[]): (value: unknown) => value is BoundShortcut[] {
  return (value): value is BoundShortcut[] => {
    if (!Array.isArray(value) || value.length > shortcuts.length) return false;
    const ids = new Set(shortcuts.map(({ id }) => id));
    return value.every(
      (item: unknown) =>
        isRecord(item) &&
        typeof item.id === "string" &&
        ids.delete(item.id) &&
        isText(item.trigger) &&
        !/\p{Cc}/u.test(item.trigger),
    );
  };
}

export function desktopEvents(request: DesktopRequest): DesktopEvents {
  let closed = false;
  let tray = false;
  let shortcuts = new Set<string>();
  let latestTray = 0;
  let latestShortcuts = 0;
  let menuRevision = 0;
  let enabled = new Set<string>();
  const commands = new Set<(id: string) => void>();
  const activations = new Set<() => void>();
  const keys = new Set<(id: string) => void>();

  function subscribe<T>(
    listeners: Set<(value: T) => void>,
    listener: (value: T) => void,
  ): () => void {
    if (closed) throw new DesktopError("unavailable");
    if (typeof listener !== "function") throw new DesktopError("invalid");
    const receive = (value: T): void => {
      listener(value);
    };
    listeners.add(receive);
    return () => {
      listeners.delete(receive);
    };
  }

  return {
    services: {
      onApplicationMenu: (listener) => subscribe(commands, listener),
      async setApplicationMenu(groups) {
        const parsed = parseMenus(groups);
        if (!parsed) return invalid();
        await request(
          { op: "setApplicationMenu", menus: parsed.menus },
          (value) => value === null,
          (id) => {
            if (id > menuRevision) {
              menuRevision = id;
              enabled = parsed.enabled;
            }
          },
        );
      },
      onGlobalShortcut: (listener) => subscribe(keys, listener),
      onTray: (listener) => subscribe(activations, listener),
      async setTray(options) {
        let entry = null;
        if (options !== null) {
          if (!isRecord(options)) return invalid();
          const { title, icon, tooltip = title } = options;
          if (
            !isLabel(title) ||
            !isText(tooltip) ||
            typeof icon !== "string" ||
            !/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/.test(icon)
          )
            return invalid();
          entry = { title, icon, tooltip };
        }
        await request(
          { op: "setTray", tray: entry },
          (value) => value === null,
          (id) => {
            if (id > latestTray) {
              latestTray = id;
              tray = entry !== null;
            }
          },
        );
      },
      setGlobalShortcuts(entries) {
        const list = parseShortcuts(entries);
        if (!list) return invalid();
        return request(
          { op: "setGlobalShortcuts", shortcuts: list },
          boundTo(list),
          (id, bindings) => {
            if (id > latestShortcuts) {
              latestShortcuts = id;
              shortcuts = new Set(bindings.map((binding) => binding.id));
            }
          },
        );
      },
    },
    receive(record) {
      if (record.type === "applicationMenu") {
        const { revision, id } = record;
        if (revision === menuRevision && typeof id === "string" && enabled.has(id))
          tell([...commands], id);
        return true;
      }
      if (record.type === "tray") {
        if (tray && record.action === "activate") tell([...activations], undefined);
        return true;
      }
      if (record.type === "globalShortcut") {
        if (typeof record.id === "string" && shortcuts.has(record.id)) tell([...keys], record.id);
        return true;
      }
      return false;
    },
    close() {
      closed = true;
      commands.clear();
      enabled.clear();
      activations.clear();
      keys.clear();
      shortcuts.clear();
    },
  };
}
