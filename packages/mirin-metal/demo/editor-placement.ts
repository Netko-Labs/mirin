/** Store only the frame of a numbered window. A document's name and
 * contents never become part of the file name or the saved preference. */
import { constants } from "node:fs";
import { lstat, mkdir, open, unlink } from "node:fs/promises";
import { join } from "node:path";
import type { DesktopServices, DesktopWindowBounds } from "../src/index.ts";
import { saveDocument } from "./editor-file.ts";

export interface EditorPlacement {
  remember(desktop: DesktopServices): Promise<void>;
  restore(desktop: DesktopServices): Promise<boolean>;
  forget(): Promise<void>;
}

function missing(error: unknown): boolean {
  return error instanceof Error && "code" in error && error.code === "ENOENT";
}

function frame(value: unknown): value is DesktopWindowBounds {
  if (!value || typeof value !== "object") return false;
  const keys = ["displayId", "x", "y", "width", "height"];
  return (
    Object.keys(value).length === keys.length &&
    keys.every((key) => Object.hasOwn(value, key) && typeof Reflect.get(value, key) === "number")
  );
}

export function editorPlacement(directory: string, slot: number): EditorPlacement {
  if (!Number.isSafeInteger(slot) || slot < 1) throw new Error("Invalid window number");
  const file = join(directory, `window-${slot}.json`);
  async function check(): Promise<void> {
    const info = await lstat(directory);
    const uid = process.geteuid?.();
    if (
      !info.isDirectory() ||
      (uid !== undefined && (info.uid !== uid || (info.mode & 0o022) !== 0))
    )
      throw new Error("Unsafe window preferences directory");
  }
  return {
    async remember(desktop) {
      const bounds = await desktop.windowBounds();
      await mkdir(directory, { recursive: true, mode: 0o700 });
      await check();
      await saveDocument(file, JSON.stringify(bounds));
    },
    async restore(desktop) {
      let saved: unknown;
      try {
        await check();
        const input = await open(
          file,
          constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0),
        );
        try {
          const info = await input.stat();
          const bytes = Buffer.alloc(1025);
          if (!info.isFile() || info.size > 1024) throw new Error("Invalid window preference");
          const { bytesRead } = await input.read(bytes);
          if (bytesRead !== info.size) throw new Error("Window preference changed");
          saved = JSON.parse(bytes.toString("utf8", 0, bytesRead));
        } finally {
          await input.close();
        }
      } catch (error) {
        if (missing(error)) return false;
        throw new Error("Could not read the saved position", { cause: error });
      }
      if (!frame(saved)) throw new Error("Invalid window preference");
      // The desktop channel validates the numeric limits. The active host
      // chooses the nearest usable frame for today's display configuration.
      await desktop.setWindowBounds(saved);
      return true;
    },
    async forget() {
      try {
        await check();
        await unlink(file);
      } catch (error) {
        if (!missing(error)) throw error;
      }
    },
  };
}
