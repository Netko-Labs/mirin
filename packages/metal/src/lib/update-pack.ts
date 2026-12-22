/** Publisher-side packaging. Sign the resulting payload bytes offline. */
import { lstat, mkdir, open, realpath, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { validateAppId } from "./app-directories.ts";
import { updateUrl } from "./update-download.ts";
import { type BundleBytes, inspectLayout, measureBundle } from "./update-layout.ts";
import { macIdentity } from "./update-signature.ts";
import { packTree } from "./update-tree-pack.ts";

interface PackOptions {
  root: string;
  output: string;
  appId: string;
  url: string;
  release: number;
  kind: "bundle" | "tree";
}

export function parsePack(args: readonly string[]): PackOptions {
  const [input, ...rest] = args;
  if (!input || input.startsWith("-")) throw new Error("Expected an application directory");
  const flags = new Map<string, string>();
  for (let i = 0; i < rest.length; i += 2) {
    const key = rest[i];
    const value = rest[i + 1];
    if (
      !key ||
      !["--id", "--out", "--url", "--release", "--kind"].includes(key) ||
      flags.has(key) ||
      !value ||
      value.startsWith("-")
    )
      throw new Error("Invalid update option");
    flags.set(key, value);
  }
  const appId = flags.get("--id");
  const output = flags.get("--out");
  const number = flags.get("--release");
  const kind = flags.get("--kind") ?? "bundle";
  if (kind !== "bundle" && kind !== "tree") throw new Error("Expected --kind bundle or tree");
  if (
    !appId ||
    !output ||
    !number ||
    !/^[1-9]\d*$/.test(number) ||
    !Number.isSafeInteger(Number(number))
  )
    throw new Error("Provide --id, --release, --url and --out");
  validateAppId(appId);
  return {
    root: resolve(input),
    output: resolve(output),
    appId,
    release: Number(number),
    url: updateUrl(flags.get("--url")),
    kind,
  };
}

async function packBundle(root: string, output: string): Promise<BundleBytes> {
  const handle = await open(join(output, "application.bin"), "wx", 0o600);
  return measureBundle(root, handle).finally(() => handle.close());
}

export async function packUpdate(args: readonly string[]): Promise<void> {
  if (process.platform !== "darwin" && process.platform !== "linux")
    throw new Error("Whole application releases require macOS or Linux");
  const { root, output, appId, release, url, kind } = parsePack(args);
  const isTree = kind === "tree";
  if (isTree && process.platform !== "darwin") throw new Error("Tree releases require macOS");
  if (!(await lstat(root)).isDirectory()) throw new Error("Expected a standalone app directory");
  if (!isTree) await inspectLayout(root, appId);
  if (process.platform === "darwin") await macIdentity(root, appId);
  const source = await realpath(root);
  const parent = await realpath(dirname(output));
  if (parent === source || parent.startsWith(`${source}/`))
    throw new Error("Write updates outside the application directory");
  await mkdir(output, { mode: 0o700 });
  try {
    const contents = isTree
      ? { version: 4, kind, ...(await packTree(root, output, appId)) }
      : { version: 3, kind, ...(await packBundle(root, output)) };
    const payload = {
      platform: process.platform,
      arch: process.arch,
      appId,
      release,
      url,
      ...contents,
    };
    await writeFile(join(output, "payload.json"), JSON.stringify(payload), {
      mode: 0o600,
      flag: "wx",
    });
  } catch (error) {
    await rm(output, { recursive: true, force: true });
    throw error;
  }
}
