/** Publish a packed application as a GitHub release, through the `gh` command. */
import { mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { githubReleases } from "../updates.ts";
import { validateAppId } from "./app-directories.ts";
import { checkPinnedUpdate } from "./update-check.ts";
import type { Download } from "./update-download.ts";
import { type SigningKey, sealPayload } from "./update-key.ts";
import { packUpdate } from "./update-pack.ts";
import { isNewer, isVersion } from "./update-release.ts";
import { plistValue } from "./update-signature.ts";

export interface PublishOptions {
  root: string;
  appId: string;
  repository: string;
  /** Leave the release a draft, so other machines can add their platform. */
  isDraft: boolean;
  keyFile?: string;
  notes?: string;
  /** What the new tag points at. GitHub takes the default branch otherwise. */
  commit?: string;
}

/** `gh` and the network, so tests can stand in for GitHub. */
export interface PublishParts {
  gh(args: readonly string[]): Promise<{ code: number; stdout: string; stderr: string }>;
  download: Download;
  log(message: string): void;
}

interface Existing {
  isDraft: boolean;
  assets: string[];
}

const LIMIT = 2 * 1024 ** 3;
const ATTEMPTS = 15;
const PAUSE_MS = 2000;

export function parsePublish(args: readonly string[]): PublishOptions {
  const [root, ...rest] = args;
  if (!root || root.startsWith("-")) throw new Error("Expected an application directory");
  const isDraft = rest.includes("--draft");
  const flags = new Map<string, string>();
  const pairs = rest.filter((arg) => arg !== "--draft");
  for (let i = 0; i < pairs.length; i += 2) {
    const [key = "", value = ""] = pairs.slice(i, i + 2);
    if (
      !["--id", "--github", "--key", "--notes", "--commit"].includes(key) ||
      flags.has(key) ||
      !value ||
      value.startsWith("-")
    )
      throw new Error("Invalid release option");
    flags.set(key, value);
  }
  const appId = flags.get("--id");
  const repository = flags.get("--github");
  const commit = flags.get("--commit");
  if (!appId || !repository) throw new Error("Provide --id and --github");
  validateAppId(appId);
  githubReleases(repository);
  if (commit && !/^[0-9a-f]{40}$/.test(commit)) throw new Error("Expected a full commit hash");
  return {
    root: resolve(root),
    appId,
    repository,
    isDraft,
    keyFile: flags.get("--key"),
    notes: flags.get("--notes"),
    commit,
  };
}

/** The app reports this version itself, so a release can't claim another one. */
async function builtVersion(root: string): Promise<string> {
  const version = await plistValue(root, "CFBundleShortVersionString").catch(() => undefined);
  if (!isVersion(version))
    throw new Error("Build the application with --version, so it knows its own release");
  return version;
}

export async function publishRelease(
  { root, appId, repository, isDraft, notes, commit }: PublishOptions,
  { privateKey, publicKey }: SigningKey,
  { gh, download, log }: PublishParts,
): Promise<string> {
  const run = async (...args: string[]): Promise<string> => {
    const { code, stdout, stderr } = await gh([...args, "--repo", repository]);
    if (code !== 0) throw new Error(`gh ${args.slice(0, 2).join(" ")}: ${stderr.trim()}`);
    return stdout;
  };
  const manifestUrl = githubReleases(repository);
  const work = await mkdtemp(join(tmpdir(), "mirin-release-"));

  async function live(): Promise<number | string | undefined> {
    const { status } = await download(manifestUrl, { method: "HEAD", decompress: false });
    if (status === 404) return undefined;
    const options = { appId, currentRelease: 0, manifestUrl, publicKey, maxBytes: LIMIT };
    return (await checkPinnedUpdate(options, work, download))?.release;
  }

  async function existing(tag: string): Promise<Existing | undefined> {
    const view = ["release", "view", tag, "--repo", repository, "--json", "isDraft,assets"];
    const { code, stdout, stderr } = await gh(view);
    if (code !== 0 && /release not found/i.test(stderr)) return undefined;
    if (code !== 0) throw new Error(`gh release view: ${stderr.trim()}`);
    const found = JSON.parse(stdout) as { isDraft: boolean; assets: { name: string }[] };
    return { isDraft: found.isDraft, assets: found.assets.map(({ name }) => name) };
  }

  try {
    const version = await builtVersion(root);
    const { stdout } = await gh(["repo", "view", repository, "--json", "visibility"]);
    if (!stdout.includes('"PUBLIC"'))
      throw new Error(`${repository} is not a public repository that gh can see`);
    const latest = await live();
    if (latest !== undefined && !isNewer(version, latest))
      throw new Error(`${latest} is already out, and ${version} is not newer`);

    const tag = `v${version}`;
    const manifest = basename(new URL(manifestUrl).pathname);
    const before = await existing(tag);
    if (before && !before.isDraft && before.assets.includes(manifest))
      throw new Error(`${tag} is already published for this platform`);

    const title = basename(root, ".app");
    const target = `${process.platform}-${process.arch}`;
    const name = `${title.replace(/[^\w.-]+/g, "-")}-${version}-${target}.pack`;
    const url = `https://github.com/${repository}/releases/download/${tag}/${name}`;
    const packed = join(work, "packed");
    log(`Packing ${title} ${version}`);
    const packing = ["--id", appId, "--release", version, "--kind", "pack", "--url", url];
    await packUpdate([root, ...packing, "--out", packed]);
    await rename(join(packed, "application.pack"), join(packed, name));
    const payload = await readFile(join(packed, "payload.json"));
    await writeFile(join(packed, manifest), await sealPayload(payload, privateKey));

    if (!before)
      await run(
        ...["release", "create", tag, "--draft", "--title", `${title} ${version}`],
        ...(notes ? ["--notes-file", resolve(notes)] : ["--generate-notes"]),
        ...(commit ? ["--target", commit] : []),
      );
    log(`Uploading to ${repository}`);
    // The manifest goes last: a copy never hears of a release that isn't whole.
    for (const file of [name, manifest])
      await run("release", "upload", tag, join(packed, file), ...(before ? ["--clobber"] : []));
    if (isDraft) return `${tag} waits as a draft. Publish it on GitHub when it is complete`;

    if (before?.isDraft !== false) await run("release", "edit", tag, "--draft=false", "--latest");
    for (let attempt = 0; attempt < ATTEMPTS; attempt++) {
      if ((await live().catch(() => undefined)) === version)
        return `Published ${tag}. Installed copies find it at their next check`;
      await Bun.sleep(PAUSE_MS);
    }
    throw new Error(`${tag} is published, but ${manifestUrl} doesn't offer it yet`);
  } finally {
    await rm(work, { recursive: true, force: true });
  }
}

export async function runGh(args: readonly string[]): ReturnType<PublishParts["gh"]> {
  const gh = Bun.which("gh");
  if (!gh) throw new Error("Install the GitHub command line tool: https://cli.github.com");
  const child = Bun.spawn([gh, ...args], { stdin: "ignore", stdout: "pipe", stderr: "pipe" });
  const [code, stdout, stderr] = await Promise.all([
    child.exited,
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
  ]);
  return { code, stdout, stderr };
}
