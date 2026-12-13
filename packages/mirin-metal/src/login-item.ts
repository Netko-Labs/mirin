import { basename, dirname } from "node:path";

import { appPaths } from "./app-paths.ts";
import { validateAppId } from "./lib/app-directories.ts";
import { macLoginItem } from "./lib/macos-login.ts";
import { windowsLoginItem } from "./lib/windows-login.ts";
import { xdgLoginItem } from "./lib/xdg-login.ts";

declare const MIRIN_COMPILED_APP_ID: string;

function loginItem(appId: string, enabled?: boolean): boolean {
  validateAppId(appId);
  if (
    process.env.MIRIN_METAL_PACKAGED !== "1" ||
    typeof MIRIN_COMPILED_APP_ID !== "string" ||
    MIRIN_COMPILED_APP_ID !== appId ||
    basename(process.execPath) !== (process.platform === "win32" ? "app.exe" : "app")
  ) {
    throw new Error("Login items require this packaged application's ID");
  }
  switch (process.platform) {
    case "darwin":
      if (!process.execPath.endsWith(".app/Contents/MacOS/app"))
        throw new Error("Login items require a macOS application bundle");
      return macLoginItem(enabled);
    case "win32":
      return windowsLoginItem(appId, enabled);
    case "linux":
      return xdgLoginItem(dirname(appPaths(appId).config), appId, process.execPath, enabled);
    default:
      throw new Error("Login items require macOS, Linux or Windows");
  }
}

/** Read the current packaged app's login registration without creating one. */
export function getLoginItem(appId: string): boolean {
  return loginItem(appId);
}

/** Change autostart only in response to an explicit user preference. */
export function setLoginItem(appId: string, enabled: boolean): void {
  if (typeof enabled !== "boolean") throw new Error("Expected a login item preference");
  loginItem(appId, enabled);
}
