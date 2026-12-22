/** Publisher side of a tree release: an index and one object per content. */
import { appendFile, mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { macIdentity } from "./update-signature.ts";
import { type Content, INDEX_LIMIT, objectsOf, parseTree, type TreeFile } from "./update-tree.ts";
import { digestOf, scanTree, treeMatches, writeTree } from "./update-tree-files.ts";

const LEVEL = 19;
const PARALLEL = 4;
const LIMIT = 2 * 1024 ** 3;

const contentOf = (bytes: Uint8Array): Content => ({
  size: bytes.byteLength,
  sha256: new Bun.CryptoHasher("sha256").update(bytes).digest("hex"),
});

async function packObject(path: string, objects: string): Promise<Content> {
  const packed = await Bun.zstdCompress(await readFile(path), { level: LEVEL });
  const object = contentOf(packed);
  await writeFile(join(objects, object.sha256), packed, { mode: 0o600 });
  return object;
}

/** Rebuild the application from the objects alone, as a new installation would. */
async function prove(output: string, root: string, id: string, index: Uint8Array): Promise<void> {
  const proof = join(output, "proof");
  const copy = join(proof, basename(root));
  await mkdir(copy, { recursive: true, mode: 0o755 });
  try {
    const tree = parseTree(index, LIMIT);
    await writeTree(copy, tree, new Map(), join(output, "objects"));
    if (!(await treeMatches(copy, tree)))
      throw new Error("The packed release does not rebuild the application");
    await macIdentity(copy, id);
  } finally {
    await rm(proof, { recursive: true, force: true });
  }
}

export async function packTree(root: string, output: string, id: string): Promise<Content> {
  const objects = join(output, "objects");
  await mkdir(objects, { mode: 0o700 });
  const found = await scanTree(root);
  if (found.files.some(({ mode }) => (mode & 0o6022) !== 0))
    throw new Error("Expected application files that only their owner can change");
  const packed = new Map<string, Content>();
  const files: TreeFile[] = [];
  const queue = found.files.values();
  await Promise.all(
    Array.from({ length: PARALLEL }, async () => {
      for (const { path, size, mode } of queue) {
        const sha256 = await digestOf(join(root, path));
        const object = packed.get(sha256) ?? (await packObject(join(root, path), objects));
        packed.set(sha256, object);
        files.push({ path, size, sha256, executable: (mode & 0o100) !== 0, object });
      }
    }),
  );
  files.sort((a, b) => (a.path < b.path ? -1 : 1));
  const index = new TextEncoder().encode(JSON.stringify({ files, links: found.links }));
  if (index.byteLength > INDEX_LIMIT) throw new Error("The release index is too large");
  await prove(output, root, id, index);
  await writeFile(join(output, "index.json"), index, { mode: 0o600, flag: "wx" });
  return contentOf(index);
}

/** One file for hosts that hold releases as a few assets: the index, then its objects. */
export async function joinPack(output: string): Promise<void> {
  const index = join(output, "index.json");
  const objects = join(output, "objects");
  const pack = join(output, "application.pack");
  const tree = parseTree(await readFile(index), LIMIT);
  await rename(index, pack);
  for (const { sha256 } of objectsOf(tree))
    await appendFile(pack, await readFile(join(objects, sha256)));
  await rm(objects, { recursive: true });
}
