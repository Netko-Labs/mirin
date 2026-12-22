/** Read, compare and write application trees on disk. */
import { constants } from "node:fs";
import {
  copyFile,
  type FileHandle,
  lstat,
  mkdir,
  open,
  readdir,
  readlink,
  symlink,
} from "node:fs/promises";
import { dirname, join } from "node:path";
import { pipeline } from "node:stream/promises";
import { createZstdDecompress } from "node:zlib";
import { parents, type TreeFile, type TreeIndex, type TreeLink } from "./update-tree.ts";

interface FoundFile {
  path: string;
  size: number;
  mode: number;
}

interface FoundTree {
  files: FoundFile[];
  links: TreeLink[];
  directories: string[];
}

export async function scanTree(root: string): Promise<FoundTree> {
  const found: FoundTree = { files: [], links: [], directories: [] };
  async function visit(directory: string): Promise<void> {
    const entries = await readdir(join(root, directory), { withFileTypes: true });
    for (const entry of entries) {
      const path = directory ? `${directory}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        found.directories.push(path);
        await visit(path);
      } else if (entry.isSymbolicLink()) {
        found.links.push({ path, target: await readlink(join(root, path)) });
      } else if (entry.isFile()) {
        const { size, mode } = await lstat(join(root, path));
        found.files.push({ path, size, mode });
      } else throw new Error("Unexpected application entry");
    }
  }
  await visit("");
  return found;
}

async function* bytesOf(path: string): AsyncGenerator<Uint8Array> {
  const file = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    if (!(await file.stat()).isFile()) throw new Error("Expected a regular file");
    for (;;) {
      const { bytesRead, buffer } = await file.read(new Uint8Array(512 * 1024));
      if (!bytesRead) return;
      yield buffer.subarray(0, bytesRead);
    }
  } finally {
    await file.close();
  }
}

export async function digestOf(path: string): Promise<string> {
  const digest = new Bun.CryptoHasher("sha256");
  for await (const chunk of bytesOf(path)) digest.update(chunk);
  return digest.digest("hex");
}

/** Installed files the release can reuse, by content. A new engine version
 * moves most of its files to another folder without changing them. */
export async function heldContents(root: string, index: TreeIndex): Promise<Map<string, string>> {
  const sizes = new Set(index.files.map(({ size }) => size));
  const held = new Map<string, string>();
  for (const { path, size } of (await scanTree(root)).files)
    if (sizes.has(size)) held.set(await digestOf(join(root, path)), join(root, path));
  return held;
}

const modeOf = (file: TreeFile): number => (file.executable ? 0o755 : 0o644);

async function writeAll(file: FileHandle, bytes: Uint8Array): Promise<void> {
  let offset = 0;
  while (offset < bytes.length) {
    const { bytesWritten } = await file.write(bytes.subarray(offset));
    if (!bytesWritten) throw new Error("Incomplete application write");
    offset += bytesWritten;
  }
}

async function expand(object: string, path: string, file: TreeFile): Promise<void> {
  const output = await open(path, "wx", modeOf(file));
  try {
    let size = 0;
    await pipeline(
      bytesOf(object),
      createZstdDecompress(),
      async (plain: AsyncIterable<Uint8Array>) => {
        for await (const chunk of plain) {
          size += chunk.length;
          if (size > file.size) throw new Error("Application file exceeds its signed size");
          await writeAll(output, chunk);
        }
      },
    );
    await output.sync();
  } finally {
    await output.close();
  }
}

/** Clones share the installed file's storage where the volume allows it. */
async function reuse(held: string, path: string, file: TreeFile): Promise<void> {
  await copyFile(held, path, constants.COPYFILE_EXCL | constants.COPYFILE_FICLONE);
  const output = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW);
  try {
    await output.chmod(modeOf(file));
  } finally {
    await output.close();
  }
}

/** Links come last, so no file is ever written through one. */
export async function writeTree(
  root: string,
  index: TreeIndex,
  held: ReadonlyMap<string, string>,
  objects: string,
): Promise<void> {
  const folders = new Set([...index.files, ...index.links].map(({ path }) => dirname(path)));
  for (const folder of folders) await mkdir(join(root, folder), { recursive: true, mode: 0o755 });
  for (const file of index.files) {
    const path = join(root, file.path);
    const installed = held.get(file.sha256);
    if (installed) await reuse(installed, path, file);
    else await expand(join(objects, file.object.sha256), path, file);
  }
  for (const { path, target } of index.links) await symlink(target, join(root, path));
}

export async function treeMatches(root: string, index: TreeIndex): Promise<boolean> {
  const found = await scanTree(root);
  const files = new Map(index.files.map((file) => [file.path, file]));
  const links = new Map(index.links.map(({ path, target }) => [path, target]));
  const folders = new Set([...files.keys(), ...links.keys()].flatMap(parents));
  if (
    found.files.length !== files.size ||
    found.links.length !== links.size ||
    found.directories.length !== folders.size ||
    !found.directories.every((path) => folders.has(path)) ||
    !found.links.every(({ path, target }) => links.get(path) === target)
  )
    return false;
  for (const { path, size, mode } of found.files) {
    const file = files.get(path);
    if (!file || size !== file.size || (mode & 0o7777) !== modeOf(file)) return false;
    if ((await digestOf(join(root, path))) !== file.sha256) return false;
  }
  return true;
}
