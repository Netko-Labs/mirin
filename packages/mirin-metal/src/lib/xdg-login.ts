import { linkSync, lstatSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { validateAppId } from "./app-directories.ts";
import { desktopExecutable } from "./desktop-executable.ts";

/** The public API supplies the resolved XDG root and the running executable. */
export function xdgLoginItem(
  config: string,
  appId: string,
  executable: string,
  enabled?: boolean,
): boolean {
  validateAppId(appId);
  if (appId.length > 247) throw new Error("Login item id too long");
  const contents = [
    "[Desktop Entry]",
    "Type=Application",
    `Name=${appId}`,
    `Exec="${desktopExecutable(executable)}"`,
    "Terminal=false",
    "X-Mirin-LoginItem=1",
    "",
  ].join("\n");
  const folder = join(config, "autostart");
  if (enabled) mkdirSync(folder, { recursive: true, mode: 0o700 });
  const directory = lstatSync(folder, { throwIfNoEntry: false });
  if (!directory) return false;
  const uid = process.geteuid?.();
  if (!directory.isDirectory() || directory.uid !== uid || (directory.mode & 0o022) !== 0) {
    throw new Error("Unsafe autostart directory");
  }
  const target = join(folder, `${appId}.desktop`);
  const item = lstatSync(target, { throwIfNoEntry: false });
  if (item) {
    if (
      !item.isFile() ||
      item.uid !== uid ||
      item.size !== new TextEncoder().encode(contents).length ||
      readFileSync(target, "utf8") !== contents
    ) {
      throw new Error("An unrelated login item already exists");
    }
    if (enabled !== false) return true;
    unlinkSync(target);
    return false;
  }
  if (!enabled) return false;

  // Make a complete file visible atomically. link fails if a different writer
  // won the race, leaving that writer's entry intact.
  const pending = join(folder, `.mirin-${crypto.randomUUID()}.tmp`);
  writeFileSync(pending, contents, { flag: "wx", mode: 0o600 });
  try {
    linkSync(pending, target);
  } finally {
    unlinkSync(pending);
  }
  return true;
}
