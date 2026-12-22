/** Fetch only the content the installed application does not already hold. */
import { mkdir, readdir, readFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { privateDirectory } from "./private-directory.ts";
import { installedRoot, type ReleaseContents } from "./update-bundle.ts";
import { type Download, downloadTo, type Remote } from "./update-download.ts";
import { type Content, parseTree, type TreeIndex } from "./update-tree.ts";
import { heldContents, treeMatches, writeTree } from "./update-tree-files.ts";
import { verify } from "./update-verify.ts";

interface TreeRelease extends ReleaseContents {
  stage(progress: (received: number, total: number) => void): Promise<string>;
}

const PARALLEL = 6;

export const objectUrl = (index: string, sha256: string): string =>
  new URL(`objects/${sha256}`, index).href;

async function isHeld(path: string, { sha256, size }: Content): Promise<boolean> {
  return verify(path, sha256, size).then(
    () => true,
    () => false,
  );
}

async function each<T>(items: readonly T[], work: (item: T) => Promise<void>): Promise<void> {
  const queue = items.values();
  await Promise.all(
    Array.from({ length: PARALLEL }, async () => {
      for (const item of queue) await work(item);
    }),
  );
}

/** Only once this release is whole: until then an older one may still be installed. */
async function dropOthers(updates: string, name: string): Promise<void> {
  for (const entry of await readdir(updates))
    if (entry.startsWith("tree-") && entry !== name)
      await rm(join(updates, entry), { recursive: true, force: true });
}

export function treeRelease(
  id: string,
  download: Download,
  cache: string,
  remote: Remote,
  maxBytes: number,
): TreeRelease {
  let staged: TreeIndex | undefined;
  const index = (): TreeIndex => {
    if (!staged) throw new Error("The update is not downloaded");
    return staged;
  };
  return {
    async stage(progress) {
      const updates = privateDirectory(cache, "updates");
      const name = `tree-${remote.sha256}`;
      // An interrupted download resumes with the files it already verified.
      const folder = join(updates, name);
      await mkdir(folder, { recursive: true, mode: 0o700 });
      const list = join(folder, "index.json");
      if (!(await isHeld(list, remote))) {
        await rm(list, { force: true });
        await downloadTo(download, remote, list, () => {});
      }
      const next = parseTree(await readFile(list), maxBytes);
      const root = installedRoot(id);
      const held = root ? await heldContents(root, next) : new Map<string, string>();
      const wanted = new Map(
        next.files
          .filter((file) => !held.has(file.sha256))
          .map(({ object }) => [object.sha256, object]),
      );
      for (const object of [...wanted.values()])
        if (await isHeld(join(folder, object.sha256), object)) wanted.delete(object.sha256);
      const total = [...wanted.values()].reduce((sum, { size }) => sum + size, 0);
      let received = 0;
      progress(received, total);
      await each([...wanted.values()], async (object) => {
        const path = join(folder, object.sha256);
        await rm(path, { force: true });
        const url = objectUrl(remote.url, object.sha256);
        await downloadTo(download, { url, ...object }, path, (bytes) => {
          received += bytes;
          progress(received, total);
        });
      });
      await dropOthers(updates, name);
      staged = next;
      return folder;
    },
    inspect: async () => {},
    write: async (source, next, root) =>
      writeTree(next, index(), await heldContents(root, index()), source),
    matches: async (next) => treeMatches(next, index()),
  };
}
