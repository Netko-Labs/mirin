import { basename, dirname } from "node:path";

import { appPaths } from "./app-paths.ts";
import { xdgLoginItem } from "./lib/xdg-login.ts";

function configuration(appId: string): string {
  if (
    process.platform !== "linux" ||
    process.env.MIRIN_METAL_PACKAGED !== "1" ||
    basename(process.execPath) !== "app"
  ) {
    throw new Error("Login items require a packaged Linux application");
  }
  return dirname(appPaths(appId).config);
}

/** Read the current build's XDG autostart entry without creating anything. */
export function getLoginItem(appId: string): boolean {
  return xdgLoginItem(configuration(appId), appId, process.execPath);
}

/** Change autostart only in response to an explicit user preference. */
export function setLoginItem(appId: string, enabled: boolean): void {
  if (typeof enabled !== "boolean") throw new Error("Expected a login item preference");
  xdgLoginItem(configuration(appId), appId, process.execPath, enabled);
}
