/** Publisher-side packaging. Sign the resulting payload bytes offline. */
import { lstat, mkdir, open, realpath, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { validateAppId } from "./app-directories.ts";
import { updateUrl } from "./update-download.ts";
import { type BundleBytes, inspectLayout, measureBundle } from "./update-layout.ts";
import { isNumbered, isVersion, type Release } from "./update-release.ts";
import { macIdentity } from "./update-signature.ts";
import { joinPack, packTree } from "./update-tree-pack.ts";

interface PackOptions {
  root: string;
  output: string;
  appId: string;
  url: string;
  release: Release;
  kind: "bundle" | "tree" | "pack";
}

/** Only a pack carries a version. The older kinds count their releases. */
function parseRelease(value: string | undefined, kind: PackOptions["kind"]): Release {
  if (kind === "pack") {
    if (isVersion(value)) return value;
    throw new Error("Expected --release to be a version such as 0.2.0");
  }
  const number = Number(value);
  if (!value || !/^[1-9]\d*$/.test(value) || !isNumbered(number))
    throw new Error("Expected --release to be a whole number");
  return number;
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
  const kind = flags.get("--kind") ?? "bundle";
  if (kind !== "bundle" && kind !== "tree" && kind !== "pack")
    throw new Error("Expected --kind bundle, tree or pack");
  if (!appId || !output) throw new Error("Provide --id, --release, --url and --out");
  validateAppId(appId);
  return {
    root: resolve(input),
    output: resolve(output),
    appId,
    release: parseRelease(flags.get("--release"), kind),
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
  const isTree = kind !== "bundle";
  if (isTree && process.platform !== "darwin")
    throw new Error("Tree and pack releases require macOS");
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
      ? { version: kind === "pack" ? 5 : 4, kind, ...(await packTree(root, output, appId)) }
      : { version: 3, kind, ...(await packBundle(root, output)) };
    const payload = {
      platform: process.platform,
      arch: process.arch,
      appId,
      release,
      url,
      ...contents,
    };
    if (kind === "pack") await joinPack(output);
    await writeFile(join(output, "payload.json"), JSON.stringify(payload), {
      mode: 0o600,
      flag: "wx",
    });
  } catch (error) {
    await rm(output, { recursive: true, force: true });
    throw error;
  }
}
