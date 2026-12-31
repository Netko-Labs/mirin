import { existsSync } from "node:fs";
import { dirname, join } from "node:path";

/**
 * The `mirin-metal-host` installed for this platform, to pass to `spawnNativeHost`.
 * Throws when npm carries none, and inside a compiled app, where the host sits
 * beside the executable (`packagedHostPath` in `@mirinjs/metal`).
 */
export function hostPath(
  target = `${process.platform}-${process.arch}`,
  from: string = import.meta.dir,
): string {
  const name = `@mirinjs/metal-host-${target}`;
  const binary = target.startsWith("win32") ? "mirin-metal-host.exe" : "mirin-metal-host";
  let path: string | undefined;
  try {
    path = join(dirname(Bun.resolveSync(`${name}/package.json`, from)), binary);
  } catch {
    // Reported below, together with a package that lost its binary.
  }
  if (path && existsSync(path)) return path;
  throw new Error(
    `No Metal host for ${target}. Check that optional dependencies are installed (${name}), or build the host from source.`,
  );
}
