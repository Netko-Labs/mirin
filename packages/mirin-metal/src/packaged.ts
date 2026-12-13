import { dirname, join } from "node:path";

/** Resolve the host next to a driver compiled by `mirin-metal build`. */
export function packagedHostPath(): string {
  const binary = process.platform === "win32" ? "mirin-metal-host.exe" : "mirin-metal-host";
  return join(dirname(process.execPath), binary);
}
