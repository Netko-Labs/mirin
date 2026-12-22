import { resolveAppPaths } from "./lib/app-directories.ts";

export interface AppPaths {
  data: string;
  config: string;
  cache: string;
}

/** Resolve user directories for a portable app id, without creating any files. */
export function appPaths(appId: string): AppPaths {
  return resolveAppPaths(appId, process.platform, process.env);
}
