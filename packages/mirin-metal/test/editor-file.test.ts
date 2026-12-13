import { expect, test } from "bun:test";
import { chmod, mkdtemp, readdir, rm, stat, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadDocument, saveDocument } from "../demo/editor-file.ts";

test("a plain text save replaces a file only after writing and preserves its mode", async () => {
  const dir = await mkdtemp(join(tmpdir(), "mirin-editor-"));
  const path = join(dir, "two words.txt");
  try {
    await saveDocument(path, "one");
    await chmod(path, 0o640);
    await saveDocument(path, "two\n三");
    expect(await loadDocument(path)).toEqual({ path, text: "two\n三" });
    if (process.platform !== "win32") expect((await stat(path)).mode & 0o777).toBe(0o640);
    await expect(saveDocument(path, "\0")).rejects.toThrow();
    await expect(saveDocument(path, "a".repeat(1024 * 1024 + 1))).rejects.toThrow();
    expect((await loadDocument(path)).text).toBe("two\n三");
    expect(await readdir(dir)).toEqual(["two words.txt"]);
    if (process.platform !== "win32") {
      const alias = join(dir, "linked");
      await symlink(path, alias);
      await expect(saveDocument(alias, "replacement")).rejects.toThrow();
      expect((await loadDocument(path)).text).toBe("two\n三");
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test("binary, malformed, oversized and non-file input cannot become editable documents", async () => {
  const dir = await mkdtemp(join(tmpdir(), "mirin-editor-"));
  try {
    const path = join(dir, "input");
    for (const data of [
      new Uint8Array([0x61, 0]),
      new Uint8Array([0xff]),
      new Uint8Array(1024 * 1024 + 1).fill(65),
    ]) {
      await Bun.write(path, data);
      await expect(loadDocument(path)).rejects.toThrow();
    }
    await expect(loadDocument(dir)).rejects.toThrow();
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
