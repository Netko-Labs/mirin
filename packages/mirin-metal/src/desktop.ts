/** Desktop operations on the host's UI thread. A protocol version describes
 * the wire format. Specific operations may be unavailable on this platform. */
export interface DesktopServices {
  /** Null when the clipboard contains no text. */
  readText(): Promise<string | null>;
  writeText(text: string): Promise<void>;
  /** Ask the default browser to open an HTTP or HTTPS link without credentials. */
  openExternal(url: string): Promise<void>;
  /** Open an absolute path in its associated application. */
  openPath(path: string): Promise<void>;
  /** Reveal an absolute path in the file manager. */
  revealPath(path: string): Promise<void>;
  /** A snapshot of the displays the host can see. */
  displays(): Promise<DesktopDisplay[]>;
  focus(): Promise<void>;
  minimize(): Promise<void>;
  toggleZoom(): Promise<void>;
  toggleFullScreen(): Promise<void>;
  /** Absolute paths, or null when the user cancels. */
  openDialog(options?: OpenDialogOptions): Promise<string[] | null>;
  /** An absolute path, or null when the user cancels. Does not write the file. */
  saveDialog(options: SaveDialogOptions): Promise<string | null>;
  notify(title: string, body: string): Promise<void>;
  powerMode(): Promise<PowerMode>;
  preventIdleSleep(enabled: boolean): Promise<void>;
  /** Ask the user for a screenshot. Returns an absolute path or null on cancellation. */
  captureScreenshot(): Promise<string | null>;
  /** Taskbar progress from 0 through 1. Pass null to clear it. */
  setProgress(value: number | null): Promise<void>;
  /** Replace this host's macOS menu bar. Pass [] to restore the original menu. */
  setApplicationMenu(menus: readonly ApplicationMenu[]): Promise<void>;
  /** Listen for enabled commands in the current menu. Returns an unsubscribe function. */
  onApplicationMenu(listener: (id: string) => void): () => void;
  /** Replace this host's tray entry, or remove it with null. */
  setTray(options: TrayOptions | null): Promise<void>;
  /** Listen for tray activation. Returns an unsubscribe function. */
  onTray(listener: () => void): () => void;
  /** Replace this host's global shortcuts. Pass [] to release all bindings. */
  setGlobalShortcuts(shortcuts: readonly GlobalShortcut[]): Promise<BoundShortcut[]>;
  /** Listen for activations of bound shortcut IDs. Returns an unsubscribe function. */
  onGlobalShortcut(listener: (id: string) => void): () => void;
}

export interface ApplicationMenu {
  label: string;
  items: readonly ApplicationMenuItem[];
}

export type ApplicationMenuItem =
  | { type: "separator" }
  | {
      type: "command";
      id: string;
      label: string;
      /** Cmd+S or Cmd+Shift+S, with one letter or digit. */
      shortcut?: string;
      checked?: boolean;
      disabled?: boolean;
    };

export interface TrayOptions {
  title: string;
  /** Linux theme icon, macOS SF Symbol or Windows stock icon (e.g. information). */
  icon: string;
  /** Defaults to the title. */
  tooltip?: string;
}

export interface GlobalShortcut {
  /** Up to 64 ASCII letters, digits, underscores and hyphens. Unique per host. */
  id: string;
  description: string;
  /** Suggested on Linux. Required on macOS and Windows, for example Ctrl+Shift+K. */
  trigger?: string;
}

export interface BoundShortcut {
  id: string;
  /** The trigger label reported by the desktop, if any. */
  trigger: string;
}

export interface OpenDialogOptions {
  /** Pick directories instead of files. Defaults to false. */
  directory?: boolean;
  /** Allow more than one selection. Defaults to false. */
  multiple?: boolean;
}

export interface SaveDialogOptions {
  /** Absolute path of the initial directory. */
  directory: string;
  /** A suggested file name without directory components. */
  name: string;
}

interface DisplayBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface DesktopDisplay extends DisplayBounds {
  id: number;
  workArea: DisplayBounds;
  /** May be unknown on displays other than the window's current display. */
  scale: number | null;
}

export type PowerMode = "unknown" | "lowPower" | "balanced" | "highPower";

export type DesktopErrorCode =
  | "unsupported"
  | "invalid"
  | "unavailable"
  | "failed"
  | "protocol"
  | "timeout";

/** A desktop request failed. A timeout stops waiting for the reply. */
export class DesktopError extends Error {
  constructor(readonly code: DesktopErrorCode) {
    super(`Desktop request failed (${code})`);
    this.name = "DesktopError";
  }
}
