import { posix, win32 } from "node:path";

import type { AppPaths } from "../app-paths.ts";

/** One portable filename. Windows device names remain reserved even with an extension. */
export function validateAppId(id: string): void {
  if (
    typeof id !== "string" ||
    id.length > 255 ||
    !/^[a-z0-9][a-z0-9_-]*(?:\.[a-z0-9][a-z0-9_-]*)*$/i.test(id) ||
    /^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)/i.test(id)
  ) {
    throw new Error("Expected a portable application id");
  }
}

type Env = Readonly<Record<string, string | undefined>>;

export function resolveAppPaths(id: string, platform: string, env: Env): AppPaths {
  validateAppId(id);
  if (platform === "win32") {
    const absolute = (path?: string): path is string =>
      !!path && !path.includes("\0") && /^(?:[a-z]:[\\/]|\\\\[^\\/?\\.]+\\[^\\/]+)/i.test(path);
    const base = (path: string | undefined, kind: string): string => {
      if (absolute(path)) return path;
      if (absolute(env.USERPROFILE)) return win32.join(env.USERPROFILE, "AppData", kind);
      throw new Error("Expected an absolute Windows application directory");
    };
    const data = win32.join(base(env.LOCALAPPDATA, "Local"), id);
    return {
      data,
      config: win32.join(base(env.APPDATA, "Roaming"), id),
      cache: win32.join(data, "Cache"),
    };
  }

  const absolute = (path?: string): path is string =>
    !!path && !path.includes("\0") && posix.isAbsolute(path);
  const home = (suffix: string): string => {
    if (!absolute(env.HOME)) throw new Error("Expected an absolute home directory");
    return posix.join(env.HOME, suffix, id);
  };
  if (platform === "darwin") {
    const data = home("Library/Application Support");
    return { data, config: posix.join(data, "config"), cache: home("Library/Caches") };
  }

  // XDG specifies that relative values are ignored.
  const xdg = (path: string | undefined, suffix: string): string =>
    absolute(path) ? posix.join(path, id) : home(suffix);
  return {
    data: xdg(env.XDG_DATA_HOME, ".local/share"),
    config: xdg(env.XDG_CONFIG_HOME, ".config"),
    cache: xdg(env.XDG_CACHE_HOME, ".cache"),
  };
}
