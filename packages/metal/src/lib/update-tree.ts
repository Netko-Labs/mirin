/** A tree release lists every file and link of a macOS application. Each
 * file's content is a separate object, so an update fetches what changed. */
import { posix } from "node:path";

export interface Content {
  size: number;
  sha256: string;
}

export interface TreeFile extends Content {
  path: string;
  executable: boolean;
  /** The Zstandard-compressed content, stored by its own digest. */
  object: Content;
}

export interface TreeLink {
  path: string;
  target: string;
}

export interface TreeIndex {
  files: TreeFile[];
  links: TreeLink[];
}

export const INDEX_LIMIT = 4 * 1024 ** 2;
const ENTRY_LIMIT = 20_000;
/** Printable ASCII, so no two spellings of a name reach the same file. */
const PRINTABLE = /^[\x20-\x7e]{1,1024}$/;

function fields<K extends string>(value: unknown, keys: readonly K[]): Record<K, unknown> {
  if (
    typeof value !== "object" ||
    value === null ||
    Array.isArray(value) ||
    Object.keys(value).length !== keys.length ||
    !keys.every((key) => Object.hasOwn(value, key))
  )
    throw new Error("Invalid release index");
  return value as Record<K, unknown>;
}

function content(size: unknown, sha256: unknown, least: number): Content {
  if (
    typeof size !== "number" ||
    !Number.isSafeInteger(size) ||
    size < least ||
    typeof sha256 !== "string" ||
    !/^[0-9a-f]{64}$/.test(sha256)
  )
    throw new Error("Invalid content in the release index");
  return { size, sha256 };
}

function entryPath(value: unknown): string {
  if (
    typeof value !== "string" ||
    !PRINTABLE.test(value) ||
    !value.startsWith("Contents/") ||
    value.split("/").some((part) => part === "" || part === "." || part === "..")
  )
    throw new Error("Unsafe path in the release index");
  return value;
}

/** `..` may only lead: after a name it could climb out through another link. */
function linkTarget(path: string, value: unknown): string {
  if (typeof value !== "string" || !PRINTABLE.test(value))
    throw new Error("Unsafe link in the release index");
  const parts = value.split("/");
  const down = parts.slice(parts.findIndex((part) => part !== ".."));
  if (
    down.some((part) => part === "" || part === "." || part === "..") ||
    !posix.join(posix.dirname(path), value).startsWith("Contents/")
  )
    throw new Error("Unsafe link in the release index");
  return value;
}

/** Files with the same content share one object. A pack holds them in this order. */
export function objectsOf({ files }: TreeIndex): Content[] {
  return [...new Map(files.map(({ object }) => [object.sha256, object])).values()];
}

export function parents(path: string): string[] {
  const all: string[] = [];
  for (let parent = posix.dirname(path); parent !== "."; parent = posix.dirname(parent))
    all.push(parent);
  return all;
}

/** The Mac's default file system ignores case, so names are compared without it. */
function checkNames(paths: readonly string[]): void {
  const taken = new Set(paths.map((path) => path.toLowerCase()));
  if (taken.size !== paths.length) throw new Error("Repeated path in the release index");
  if (paths.some((path) => parents(path.toLowerCase()).some((parent) => taken.has(parent))))
    throw new Error("A file or link holds another entry in the release index");
}

export function parseTree(bytes: Uint8Array, maxBytes: number): TreeIndex {
  const value: unknown = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  const { files, links } = fields(value, ["files", "links"]);
  if (
    !Array.isArray(files) ||
    !Array.isArray(links) ||
    files.length === 0 ||
    files.length + links.length > ENTRY_LIMIT
  )
    throw new Error("Invalid release index");
  const index: TreeIndex = {
    files: files.map((entry: unknown) => {
      const file = fields(entry, ["path", "size", "sha256", "executable", "object"]);
      const object = fields(file.object, ["size", "sha256"]);
      if (typeof file.executable !== "boolean") throw new Error("Invalid release index");
      return {
        path: entryPath(file.path),
        ...content(file.size, file.sha256, 0),
        executable: file.executable,
        object: content(object.size, object.sha256, 1),
      };
    }),
    links: links.map((entry: unknown) => {
      const link = fields(entry, ["path", "target"]);
      const path = entryPath(link.path);
      return { path, target: linkTarget(path, link.target) };
    }),
  };
  checkNames([...index.files, ...index.links].map(({ path }) => path));
  const total = (sizes: number[]): number => sizes.reduce((sum, size) => sum + size, 0);
  if (
    total(index.files.map(({ size }) => size)) > maxBytes ||
    total(index.files.map(({ object }) => object.size)) > maxBytes
  )
    throw new Error("Application exceeds the update size limit");
  return index;
}
