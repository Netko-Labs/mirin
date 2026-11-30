import type { VersionInfo } from "../types.ts";
import { trustedBaseUrl } from "./urls.ts";

// The rule the update manifest's own version is held to (lib/manifest.ts).
const VERSION =
  /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

/** Read the bundle's `version.json`. Its `identifier`, `channel` and `name`
 *  become path segments and script text, so a file that is missing a field or
 *  carries a separator is no version at all (`null`: updates are off). */
export function parseVersionInfo(value: unknown): VersionInfo | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const source = value as Record<string, unknown>;
  const version = source.version;
  const baseUrl = source.baseUrl;
  const channel = segment(source.channel);
  const name = segment(source.name);
  const identifier = segment(source.identifier);
  if (typeof version !== "string" || version.length > 128 || !VERSION.test(version)) return null;
  if (typeof baseUrl !== "string" || !channel || !name || !identifier) return null;
  try {
    trustedBaseUrl(baseUrl);
  } catch {
    return null;
  }
  return { version, channel, baseUrl, name, identifier };
}

/** One path segment: no separators, no control characters, not `.` or `..`. */
function segment(value: unknown): string | undefined {
  if (typeof value !== "string" || value.length === 0 || value.length > 255) return undefined;
  if (value === "." || value === "..") return undefined;
  // biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what is refused
  if (/[/\\\u0000-\u001f]/.test(value)) return undefined;
  return value;
}
