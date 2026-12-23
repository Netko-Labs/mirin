import { dirname, join } from "node:path";
import { resourceIndex } from "./lib/resource-index.ts";

declare const MIRIN_COMPILED_VERSION: string;

/** The version given to `mirin-metal build --version`, or undefined without one. */
export function packagedVersion(): string | undefined {
  return (typeof MIRIN_COMPILED_VERSION === "string" && MIRIN_COMPILED_VERSION) || undefined;
}

/** Resolve the host next to a driver compiled by `mirin-metal build`. */
export function packagedHostPath(): string {
  const binary = process.platform === "win32" ? "mirin-metal-host.exe" : "mirin-metal-host";
  return join(dirname(process.execPath), binary);
}

/** Look up a file embedded by `mirin-metal build --resources <directory>`.
 * Use a slash-separated relative name and read the returned path with Bun.file.
 * Missing resources never fall back to the working directory. */
export function packagedResourcePath(name: string): string {
  const path = typeof name === "string" && resourceIndex.get(name.normalize("NFC"));
  if (!path) throw new Error("Unknown packaged resource");
  return path;
}
