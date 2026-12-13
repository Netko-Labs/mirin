/** The desktop:1 commands and their distinct reply types. */

import {
  type DesktopDisplay,
  DesktopError,
  type DesktopServices,
  type DesktopWindowBounds,
  type GlobalShortcut,
  type PowerMode,
  type TrayOptions,
} from "../desktop.ts";
import type { MenuGroup } from "./desktop-menu.ts";

export type DesktopCommand =
  | {
      op:
        | "readText"
        | "displays"
        | "windowBounds"
        | "focus"
        | "minimize"
        | "toggleZoom"
        | "toggleFullScreen"
        | "captureScreenshot"
        | "powerMode";
    }
  | { op: "writeText"; text: string }
  | { op: "setWindowBounds"; bounds: DesktopWindowBounds }
  | { op: "setAlwaysOnTop"; enabled: boolean }
  | { op: "openExternal"; url: string }
  | { op: "openPath" | "revealPath"; path: string }
  | { op: "openDialog"; directory: boolean; multiple: boolean }
  | { op: "saveDialog"; directory: string; name: string }
  | { op: "notify"; title: string; body: string }
  | { op: "setTray"; tray: Required<TrayOptions> | null }
  | { op: "setApplicationMenu"; menus: MenuGroup[] }
  | { op: "setGlobalShortcuts"; shortcuts: GlobalShortcut[] }
  | { op: "setProgress"; value: number | null }
  | { op: "preventIdleSleep"; enabled: boolean };

export type DesktopRequest = <T>(
  command: DesktopCommand,
  accepts: (value: unknown) => value is T,
  accepted?: (id: number, result: T) => void,
) => Promise<T>;

export type EventServices = Pick<
  DesktopServices,
  | "setTray"
  | "onTray"
  | "setGlobalShortcuts"
  | "onGlobalShortcut"
  | "setApplicationMenu"
  | "onApplicationMenu"
  | "onDisplayChange"
  | "onSystemSleep"
  | "onSystemWake"
>;

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function isText(value: unknown): value is string {
  // JSON can carry isolated UTF-16 surrogates, but the host needs UTF-8.
  return typeof value === "string" && value.isWellFormed() && !value.includes("\0");
}

function isPath(value: unknown): value is string {
  if (!isText(value) || /\p{Cc}/u.test(value)) return false;
  // Windows host paths are absolute disk paths. UNC and device paths are excluded.
  return process.platform === "win32" ? /^[a-z]:[\\/]/i.test(value) : value.startsWith("/");
}

function selectedPath(value: unknown): value is string | null {
  return value === null || isPath(value);
}

function isName(value: unknown): value is string {
  return (
    isText(value) &&
    value.trim() !== "" &&
    value !== "." &&
    value !== ".." &&
    !/[\p{Cc}\\/:]/u.test(value)
  );
}

function externalUrl(value: unknown): string | null {
  if (!isText(value) || /[\p{Cc}\s\\]/u.test(value) || !/^https?:\/\/[^/]/i.test(value))
    return null;
  const url = URL.parse(value);
  return url?.hostname && !url.username && !url.password ? url.href : null;
}

function hasBounds(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const { x, y, width, height } = value;
  return (
    Number.isFinite(x) &&
    Number.isFinite(y) &&
    typeof width === "number" &&
    Number.isFinite(width) &&
    width > 0 &&
    typeof height === "number" &&
    Number.isFinite(height) &&
    height > 0
  );
}

export function isDisplayId(id: unknown): id is number {
  return typeof id === "number" && Number.isSafeInteger(id) && id >= 0;
}

function isWindowBounds(value: unknown): value is DesktopWindowBounds {
  if (!isRecord(value) || Object.keys(value).length !== 5) return false;
  const { displayId, x, y, width, height } = value;
  return (
    isDisplayId(displayId) &&
    typeof x === "number" &&
    Math.abs(x) <= 1_000_000 &&
    typeof y === "number" &&
    Math.abs(y) <= 1_000_000 &&
    typeof width === "number" &&
    width >= 1 &&
    width <= 16_384 &&
    typeof height === "number" &&
    height >= 1 &&
    height <= 16_384
  );
}

function isDisplay(value: unknown): value is DesktopDisplay {
  if (!isRecord(value) || !hasBounds(value) || !hasBounds(value.workArea)) return false;
  const { id, scale } = value;
  return (
    isDisplayId(id) &&
    (scale === null || (typeof scale === "number" && Number.isFinite(scale) && scale > 0))
  );
}

export function invalid(): Promise<never> {
  return Promise.reject(new DesktopError("invalid"));
}

export function desktopServices(request: DesktopRequest, events: EventServices): DesktopServices {
  const acknowledge = async (command: DesktopCommand): Promise<void> => {
    await request(command, (result) => result === null);
  };
  return {
    ...events,
    readText: () => request({ op: "readText" }, (value) => value === null || isText(value)),
    writeText: (text) => (isText(text) ? acknowledge({ op: "writeText", text }) : invalid()),
    openExternal(link) {
      const url = externalUrl(link);
      return url ? acknowledge({ op: "openExternal", url }) : invalid();
    },
    openPath: (path) => (isPath(path) ? acknowledge({ op: "openPath", path }) : invalid()),
    revealPath: (path) => (isPath(path) ? acknowledge({ op: "revealPath", path }) : invalid()),
    displays: () =>
      request(
        { op: "displays" },
        (value): value is DesktopDisplay[] => Array.isArray(value) && value.every(isDisplay),
      ),
    windowBounds: () => request({ op: "windowBounds" }, isWindowBounds),
    setWindowBounds(value) {
      if (!isRecord(value)) return invalid();
      // A queued request must keep the exact frame validated before negotiation.
      const bounds = { ...value };
      return isWindowBounds(bounds) ? acknowledge({ op: "setWindowBounds", bounds }) : invalid();
    },
    setAlwaysOnTop: (enabled) =>
      typeof enabled === "boolean" ? acknowledge({ op: "setAlwaysOnTop", enabled }) : invalid(),
    focus: () => acknowledge({ op: "focus" }),
    minimize: () => acknowledge({ op: "minimize" }),
    toggleZoom: () => acknowledge({ op: "toggleZoom" }),
    toggleFullScreen: () => acknowledge({ op: "toggleFullScreen" }),
    openDialog(options = {}) {
      if (!isRecord(options)) return invalid();
      const { directory = false, multiple = false } = options;
      if (typeof directory !== "boolean" || typeof multiple !== "boolean") return invalid();
      return request(
        { op: "openDialog", directory, multiple },
        (value): value is string[] | null =>
          value === null ||
          (Array.isArray(value) &&
            value.length > 0 &&
            (multiple || value.length === 1) &&
            value.every(isPath)),
      );
    },
    saveDialog(options) {
      if (!isRecord(options)) return invalid();
      const { directory, name } = options;
      if (!isPath(directory) || !isName(name)) return invalid();
      return request({ op: "saveDialog", directory, name }, selectedPath);
    },
    captureScreenshot: () => request({ op: "captureScreenshot" }, selectedPath),
    setProgress: (value) =>
      value === null || (Number.isFinite(value) && value >= 0 && value <= 1)
        ? acknowledge({ op: "setProgress", value })
        : invalid(),
    notify: (title, body) =>
      isText(title) && title.trim() && isText(body)
        ? acknowledge({ op: "notify", title, body })
        : invalid(),
    powerMode: () =>
      request(
        { op: "powerMode" },
        (value): value is PowerMode =>
          value === "unknown" ||
          value === "lowPower" ||
          value === "balanced" ||
          value === "highPower",
      ),
    preventIdleSleep: (enabled) =>
      typeof enabled === "boolean" ? acknowledge({ op: "preventIdleSleep", enabled }) : invalid(),
  };
}
