import { lstatSync, mkdirSync } from "node:fs";
import { join } from "node:path";

function checkedDirectory(path: string, privateOnly: boolean): void {
  mkdirSync(path, { recursive: true, mode: 0o700 });
  const stat = lstatSync(path);
  if (!stat.isDirectory()) throw new Error("Invalid application directory");
  const uid = process.geteuid?.();
  if (
    uid !== undefined &&
    (stat.uid !== uid || (stat.mode & (privateOnly ? 0o077 : 0o022)) !== 0)
  ) {
    throw new Error("Unsafe application directory permissions");
  }
}

/** The app directory can already exist. Check it before creating anything underneath it. */
export function privateDirectory(
  base: string,
  purpose: "crash-reports" | "updates" | "update-trial",
): string {
  checkedDirectory(base, false);
  const directory = join(base, purpose);
  checkedDirectory(directory, true);
  return directory;
}
