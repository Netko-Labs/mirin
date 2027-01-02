import { DesktopError, type DesktopErrorCode, type DesktopServices } from "../desktop.ts";
import type { NativeEvent } from "../types.ts";
import { desktopEvents } from "./desktop-events.ts";
import { type DesktopCommand, desktopServices } from "./desktop-wire.ts";

interface Pending {
  activation?: { received: boolean };
  timer: ReturnType<typeof setTimeout>;
  result(value: unknown): void;
  fail(code: DesktopErrorCode): void;
}

type DesktopCapabilities = Pick<
  Extract<NativeEvent, { type: "protocol" }>,
  | "applicationMenu"
  | "popupMenu"
  | "windowPlacement"
  | "desktopEvents"
  | "clipboardFormats"
  | "desktopActions"
  | "windowSharing"
>;

interface DesktopChannel {
  services: DesktopServices;
  announce(version: 1 | undefined, capabilities?: DesktopCapabilities): void;
  command(line: string): void;
  receive(record: Record<string, unknown>): boolean;
  close(): void;
}

function hostError(value: unknown): DesktopErrorCode {
  switch (value) {
    case "invalid":
    case "unavailable":
    case "unsupported":
    case "failed":
      return value;
    default:
      return "protocol";
  }
}

/** A host has one channel for its lifetime, even across deferred window opens. */
export function desktopChannel(
  write: (line: string) => number | undefined | Promise<unknown>,
  { handshakeMs = 5_000, requestMs = 30_000, dialogMs = 15 * 60_000 } = {},
): DesktopChannel {
  let closed = false;
  let supported: boolean | undefined;
  let menus = false;
  let popups = false;
  let placement = false;
  let notifications = false;
  let formats = false;
  let actions = false;
  let sharing = false;
  let nextId = 1;
  let handshake: ReturnType<typeof setTimeout> | undefined;
  const waiting: Array<() => void> = [];
  const pending = new Map<number, Pending>();

  function close(): void {
    if (closed) return;
    closed = true;
    events.close();
    announce(undefined);
    for (const id of pending.keys()) take(id)?.fail("unavailable");
  }

  function transmit(line: string): void {
    if (closed) return;
    // A closed pipe can surface on either the write or its asynchronous flush.
    try {
      const flushed = write(line);
      if (flushed instanceof Promise) void flushed.catch(close);
    } catch {
      close();
    }
  }

  function announce(version: 1 | undefined, capabilities: DesktopCapabilities = {}): void {
    clearTimeout(handshake);
    supported = version === 1;
    menus = capabilities.applicationMenu === true;
    popups = capabilities.popupMenu === true;
    placement = capabilities.windowPlacement === true;
    sharing = capabilities.windowSharing === true;
    actions = supported && capabilities.desktopActions === true;
    formats = capabilities.clipboardFormats === true;
    notifications = supported && capabilities.desktopEvents === true;
    for (const send of waiting.splice(0)) send();
  }

  function supports(command: DesktopCommand): boolean {
    const { op } = command;
    if (op === "setTray" && command.tray?.menu) return actions;
    if (!supported) return false;
    if (op === "idleSeconds" || op === "notifyAction" || op === "confirm" || op === "setBadge")
      return actions;
    if (op === "readHtml" || op === "writeHtml" || op === "readImage" || op === "writeImage")
      return formats;
    if (op === "shareWindow" || op === "shareFrame" || op === "stopSharing") return sharing;
    if (op === "setApplicationMenu") return menus;
    if (op === "popupMenu" || op === "updatePopupMenu" || op === "closePopupMenu") return popups;
    if (op === "windowBounds" || op === "setWindowBounds" || op === "setAlwaysOnTop")
      return placement;
    return true;
  }

  function take(id: number): Pending | undefined {
    const entry = pending.get(id);
    if (entry) {
      pending.delete(id);
      clearTimeout(entry.timer);
    }
    return entry;
  }

  function request<T>(
    command: DesktopCommand,
    accepts: (value: unknown) => value is T,
    accepted?: (id: number, result: T) => void,
  ): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const fail = (code: DesktopErrorCode): void => reject(new DesktopError(code));
      const send = (): void => {
        if (closed || !supports(command)) {
          fail(closed ? "unavailable" : "unsupported");
          return;
        }
        if (!Number.isSafeInteger(nextId)) {
          fail("failed");
          return;
        }
        const id = nextId++;
        const dialog =
          command.op === "shareWindow" ||
          command.op === "confirm" ||
          command.op === "popupMenu" ||
          command.op === "openDialog" ||
          command.op === "saveDialog" ||
          command.op === "captureScreenshot" ||
          command.op === "setGlobalShortcuts";
        const timer = setTimeout(() => take(id)?.fail("timeout"), dialog ? dialogMs : requestMs);
        const activation = command.op === "notifyAction" ? { received: false } : undefined;
        pending.set(id, {
          activation,
          timer,
          fail,
          result(value) {
            if (accepts(value)) {
              // Install subscriptions before processing the next line of this same chunk.
              accepted?.(id, value);
              if (activation?.received) events.receive({ type: "notification", id }, notifications);
              resolve(value);
            } else fail("protocol");
          },
        });
        transmit(JSON.stringify({ desktop: { id, ...command } }));
      };
      if (supported !== undefined || closed) return send();
      // A host older than the patch protocol stays silent. Do not send it a
      // command it would misinterpret as a tree. A late word enables later calls.
      waiting.push(send);
      handshake ??= setTimeout(() => announce(undefined), handshakeMs);
    });
  }

  const events = desktopEvents(request);
  return {
    services: desktopServices(request, events.services),
    close,
    announce,
    command(line) {
      // A deferred open or hide must not overtake a desktop request waiting
      // for negotiation. Hosts with no queued requests get commands at once.
      if (waiting.length) waiting.push(() => transmit(line));
      else transmit(line);
    },
    receive(record) {
      // The portal can deliver a click before add_notification returns.
      if (record.type === "notification") {
        if (!actions || typeof record.id !== "number" || Object.keys(record).length !== 2)
          return true;
        const early = pending.get(record.id)?.activation;
        if (early) {
          early.received = true;
          return true;
        }
      }
      if (record.type !== "desktop") return events.receive(record, notifications);
      const { id, result, error } = record;
      if (typeof id !== "number" || !Number.isSafeInteger(id) || id <= 0) return true;
      const item = take(id);
      if (!item) return true;
      if ("error" in record) item.fail("result" in record ? "protocol" : hostError(error));
      else if ("result" in record) item.result(result);
      else item.fail("protocol");
      return true;
    },
  };
}
