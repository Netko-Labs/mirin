/**
 * The app's name, id, release channel and version, read from `mirin.config.ts`
 * and `package.json`. Each becomes a path segment that `build`, `dev` and
 * `release` delete and recreate, so they are checked once, where the config is
 * read, before any path is made from them.
 */

/** Names the CLI's own files and folders take beside the app's, in `build/` and
 *  `.mirin/`: an app called one of these would be deleted as the other. */
const RESERVED_NAMES = new Set(["release", "dev", "workers", "sidecars", "host", "host.exe"]);

// biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what is refused
const UNSAFE_SEGMENT = /[/\\\u0000-\u001f\u007f]/;

/** The app name: one folder name, not one of the CLI's own. */
export function safeAppName(value: unknown): string {
  if (typeof value !== "string" || value.length === 0 || value !== value.trim()) {
    throw new Error(
      `[mirin] invalid app name ${JSON.stringify(value)}: it must be a non-empty string with no space at either end.`,
    );
  }
  if (value === "." || value === ".." || UNSAFE_SEGMENT.test(value)) {
    throw new Error(
      `[mirin] invalid app name ${JSON.stringify(value)}: it names the app's folder, so it cannot be "." or ".." or contain a path separator or a control character.`,
    );
  }
  if (RESERVED_NAMES.has(value.toLowerCase())) {
    throw new Error(
      `[mirin] invalid app name "${value}": the build keeps a folder of its own by that name.`,
    );
  }
  return value;
}

/** The app id (reverse-DNS): letters, digits, ".", "_" and "-". */
export function safeAppId(value: unknown): string {
  if (
    typeof value !== "string" ||
    !/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(value) ||
    value.endsWith(".")
  ) {
    throw new Error(
      `[mirin] invalid app id ${JSON.stringify(value)}: use a reverse-DNS id of letters, digits, ".", "_" or "-".`,
    );
  }
  return value;
}

/** The release channel: the first part of every artifact's file name. */
export function safeChannel(value: unknown): string {
  if (typeof value !== "string" || !/^[A-Za-z0-9][A-Za-z0-9_-]*$/.test(value)) {
    throw new Error(
      `[mirin] invalid release channel ${JSON.stringify(value)}: use letters, digits, "_" or "-".`,
    );
  }
  return value;
}

const SEMVER =
  /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

/** A version the updater will take: installed apps refuse an update manifest
 *  whose version is not three-part semver, so a release must not write one. */
export function releaseVersion(value: unknown): string {
  if (typeof value !== "string" || value.length > 128 || !SEMVER.test(value)) {
    throw new Error(
      `[mirin] invalid release version ${JSON.stringify(value)}: the updater only accepts semver (1.2.3, 1.2.3-beta.1), and installed apps would ignore this release.`,
    );
  }
  return value;
}
