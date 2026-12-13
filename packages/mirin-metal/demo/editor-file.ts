/** Plain text only. Keep the file being replaced intact if writing fails. */
import { constants } from "node:fs";
import { lstat, open, rename, unlink } from "node:fs/promises";
import { dirname, join } from "node:path";

const LIMIT = 1024 * 1024;

export interface Document {
  path?: string;
  text: string;
}

export async function loadDocument(path: string): Promise<Document> {
  const file = await open(path, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0));
  try {
    const info = await file.stat();
    if (!info.isFile() || info.size > LIMIT) throw new Error("Choose a text file up to 1 MiB.");
    const buffer = new Uint8Array(LIMIT + 1);
    let used = 0;
    while (used <= LIMIT) {
      const { bytesRead } = await file.read(buffer, used, buffer.length - used, null);
      if (!bytesRead) break;
      used += bytesRead;
    }
    if (used > LIMIT) throw new Error("Choose a text file up to 1 MiB.");
    const bytes = buffer.subarray(0, used);
    if (bytes.includes(0)) throw new Error("Choose a plain text file.");
    return { path, text: new TextDecoder("utf-8", { fatal: true }).decode(bytes) };
  } finally {
    await file.close();
  }
}

export async function saveDocument(path: string, text: string): Promise<void> {
  if (text.includes("\0") || !text.isWellFormed() || Buffer.byteLength(text) > LIMIT)
    throw new Error("Save plain UTF-8 text up to 1 MiB.");
  const original = await lstat(path).catch((error: unknown) => {
    if (error instanceof Error && "code" in error && error.code === "ENOENT") return undefined;
    throw error;
  });
  if (original && !original.isFile()) throw new Error("Choose a regular file.");
  const temp = join(dirname(path), `.mirin-${crypto.randomUUID()}.tmp`);
  const handle = await open(temp, "wx", 0o600);
  try {
    try {
      await handle.writeFile(text);
      if (original) await handle.chmod(original.mode & 0o777);
      await handle.sync();
    } finally {
      await handle.close();
    }
    await rename(temp, path);
  } catch (error) {
    await unlink(temp).catch(() => {});
    throw error;
  }
}
