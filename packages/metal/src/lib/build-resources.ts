import { constants } from "node:fs";
import { lstat, mkdir, open, readdir, realpath, writeFile } from "node:fs/promises";
import { isAbsolute, join, relative, sep } from "node:path";
import type { BunPlugin } from "bun";

/** Snapshot only regular, portable files into the private staging directory.
 * The compiler sees numbered files so user filenames never become import
 * specifiers. Bun's file loader embeds the bytes in the signed driver. */
export async function buildResources(root: string, stage: string): Promise<BunPlugin> {
  if (!(await lstat(root)).isDirectory()) throw new Error("Expected a resources directory");
  const base = await realpath(root);
  const fromRoot = relative(base, await realpath(stage));
  if (!fromRoot.startsWith(`..${sep}`) && fromRoot !== ".." && !isAbsolute(fromRoot))
    throw new Error("Build output must be outside the resources directory");

  const scratch = join(stage, ".resources");
  await mkdir(scratch, { mode: 0o700 });
  const imports: string[] = [];
  const rows: string[] = [];
  let total = 0;
  async function collect(directory: string, prefix: string): Promise<void> {
    const names = new Set<string>();
    for (const name of (await readdir(directory)).sort()) {
      const key = prefix + name.normalize("NFC");
      const folded = key.toLowerCase();
      if (
        key.length > 1024 ||
        name.startsWith(".") ||
        name.endsWith(".") ||
        name.trim() !== name ||
        /[<>:"\\|?*\p{Cc}]/u.test(name) ||
        /^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)/i.test(name) ||
        names.has(folded)
      ) {
        throw new Error("Expected unique, portable resource names without hidden files");
      }
      names.add(folded);
      const path = join(directory, name);
      const info = await lstat(path);
      if (info.isDirectory()) {
        await collect(path, `${key}/`);
        continue;
      }
      if (!info.isFile() || info.nlink !== 1)
        throw new Error("Resources must be single-link regular files");
      total += info.size;
      if (imports.length >= 4096 || total > 256 * 1024 ** 2)
        throw new Error("Resources exceed 4096 files or 256 MiB");
      const source = await open(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
      const index = imports.length;
      const file = join(scratch, `${index}.bin`);
      try {
        const current = await source.stat();
        if (
          !current.isFile() ||
          current.nlink !== 1 ||
          info.dev !== current.dev ||
          info.ino !== current.ino ||
          info.size !== current.size ||
          (await realpath(path)) !== path
        )
          throw new Error("Resource changed during build");
        // Read at most the validated size even if the source grows mid-copy.
        const bytes = Buffer.alloc(current.size);
        let offset = 0;
        while (offset < bytes.length) {
          const { bytesRead } = await source.read(bytes, offset, bytes.length - offset, offset);
          if (!bytesRead) throw new Error("Resource changed during build");
          offset += bytesRead;
        }
        const after = await source.stat();
        if (after.size !== current.size || after.mtimeMs !== current.mtimeMs || after.nlink !== 1)
          throw new Error("Resource changed during build");
        await writeFile(file, bytes, { flag: "wx", mode: 0o600 });
      } finally {
        await source.close();
      }
      imports.push(`import file${index} from ${JSON.stringify(file)} with {type:"file"};`);
      rows.push(`[${JSON.stringify(key)}, file${index}]`);
    }
  }
  await collect(base, "");
  const modulePath = await realpath(join(import.meta.dir, "resource-index.ts"));
  const contents = `${imports.join("\n")}\nexport const resourceIndex = new Map([${rows.join(",")}]);`;
  return {
    name: "mirin-packaged-resources",
    setup(build) {
      build.onLoad({ filter: /[\\/]resource-index\.ts$/ }, async ({ path }) => {
        if ((await realpath(path)) === modulePath) return { contents, loader: "ts" };
      });
    },
  };
}
