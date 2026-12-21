// Prepare immutable npm tarballs without credentials. CI publishes them only after every check succeeds.
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync } from "node:fs";
import { join } from "node:path";

export const libraries = ["metal", "metal-ui"]; // Dependencies first.
const scope = "@mirinjs";
const registry = "https://registry.npmjs.org";

function run(...command: string[]): string {
  const result = Bun.spawnSync(command);
  if (result.exitCode !== 0) throw new Error(result.stderr.toString());
  return result.stdout.toString().trim();
}

/** `main` and each `dashi-X.Y` have different APIs, so each owns a dist-tag. */
export function tagFor(branch: string): string {
  if (branch === "main") return "next";
  if (/^dashi-\d+\.\d+$/.test(branch)) return branch;
  throw new Error(`${branch} is not a release branch`);
}

export function checkCandidate(folder: string, manifest: string): string {
  const pkg = JSON.parse(manifest);
  if (!libraries.includes(folder) || pkg.name !== `${scope}/${folder}` || pkg.private)
    throw new Error(`Unexpected package in ${folder}`);
  const version = pkg.version;
  if (typeof version !== "string" || !/^\d+\.\d+\.\d+-alpha\.\d+$/.test(version)) {
    throw new Error(`${pkg.name} must stay on the alpha prerelease line`);
  }
  if (
    pkg.publishConfig?.access !== "public" ||
    pkg.publishConfig?.tag !== "next" ||
    pkg.publishConfig.registry
  ) {
    throw new Error(`${pkg.name} must publish publicly to next on npm`);
  }
  return version;
}

export function publication(
  version: string,
  versions: string[],
  tag: string,
  tagged: string | undefined,
): "compare" | "publish" {
  if (versions.includes(version)) return "compare";
  if (tagged && Bun.semver.order(version, tagged) <= 0)
    throw new Error(`Refusing to move ${tag} from ${tagged} to ${version}`);
  return "publish";
}

// npm versions can write different tar headers. Compare every file, without extracting to disk.
export async function sameContents(left: Uint8Array, right: Uint8Array): Promise<boolean> {
  const a = await new Bun.Archive(left).files();
  const b = await new Bun.Archive(right).files();
  if (a.size !== b.size || !a.has("package/package.json")) return false;
  for (const [name, file] of a) {
    const other = b.get(name);
    if (
      !other ||
      !Buffer.from(await file.arrayBuffer()).equals(Buffer.from(await other.arrayBuffer()))
    )
      return false;
  }
  return true;
}

async function get(path: string): Promise<Response> {
  const response = await fetch(registry + path, { headers: { accept: "application/json" } });
  if (!response.ok) throw new Error(`npm returned ${response.status} for ${path}`);
  return response;
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

async function published(
  name: string,
): Promise<{ versions: string[]; tags: Record<string, unknown> }> {
  const data: unknown = await (await get(`/${name.replace("/", "%2f")}`)).json();
  if (!object(data) || data.name !== name || !object(data.versions) || !object(data["dist-tags"])) {
    throw new Error(`Invalid npm response for ${name}`);
  }
  return { versions: Object.keys(data.versions), tags: data["dist-tags"] };
}

async function checkPins(manifest: string, ready: Set<string>): Promise<void> {
  const pkg = JSON.parse(manifest);
  for (const [name, pin] of Object.entries({ ...pkg.dependencies, ...pkg.peerDependencies })) {
    if (!/^@(dashios|mirinjs)\/[a-z-]+$/.test(name)) continue;
    const spec = `${name}@${pin}`;
    if (ready.has(spec)) continue;
    if (typeof pin !== "string" || !(await published(name)).versions.includes(pin)) {
      throw new Error(`Publish ${spec} before ${pkg.name}`);
    }
    ready.add(spec);
  }
}

async function prepare(
  folder: string,
  tag: string,
  output: string,
  temp: string,
  ready: Set<string>,
): Promise<void> {
  const dir = `packages/${folder}`;
  const name = `${scope}/${folder}`;
  const manifest = readFileSync(`${dir}/package.json`, "utf8");
  const version = checkCandidate(folder, manifest);
  const spec = `${name}@${version}`;
  const filename = `${scope.slice(1)}-${folder}-${version}.tgz`;
  const packed = run(
    "npm",
    "pack",
    `./${dir}`,
    "--ignore-scripts",
    "--silent",
    "--pack-destination",
    temp,
  );
  if (packed !== filename) throw new Error(`Unexpected tarball for ${spec}`);
  const file = join(temp, filename);
  const { versions, tags } = await published(name);
  const tagged = tags[tag];
  if (tagged !== undefined && typeof tagged !== "string")
    throw new Error(`Invalid ${tag} tag for ${name}`);
  if (publication(version, versions, tag, tagged) === "compare") {
    const remote = await get(`/${name}/-/${folder}-${version}.tgz`);
    if (!(await sameContents(await Bun.file(file).bytes(), await remote.bytes())))
      throw new Error(`${spec} differs from npm. Bump the version.`);
    ready.add(spec);
    console.log(`Already published ${spec}`);
    return;
  }
  await checkPins(manifest, ready);
  ready.add(spec);
  console.log(`Ready to publish ${spec} to ${tag}`);
  renameSync(file, join(output, `${libraries.indexOf(folder)}-${filename}`));
}

if (import.meta.main) {
  const [branch, output] = Bun.argv.slice(2);
  if (!branch || !output) throw new Error("Expected a release branch and a new output directory");
  const tag = tagFor(branch);
  mkdirSync(output);
  const temp = mkdtempSync(join(output, ".packing-"));
  const ready = new Set<string>();
  try {
    // Every library, not just this merge's: an earlier merge may have failed before its upload.
    for (const folder of libraries) await prepare(folder, tag, output, temp, ready);
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}
