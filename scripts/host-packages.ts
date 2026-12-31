// Pack the prebuilt hosts for npm without credentials. CI publishes what `ready` lists.
//   bun scripts/host-packages.ts needed                        "true" when npm lacks this version
//   bun scripts/host-packages.ts platform TARGET BINARY OUT    one platform's package
//   bun scripts/host-packages.ts main OUT                      the package that picks one
//   bun scripts/host-packages.ts ready OUT                     archives to publish, in order
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { crateLicenses } from "./lib/crate-licenses.ts";
import {
  binaryName,
  crateVersion,
  HOST,
  isReleaseNeeded,
  mainManifest,
  parseTarget,
  platformManifest,
  publishOrder,
  type Release,
} from "./lib/host-packages.ts";
import { publication } from "./prepare-library-release.ts";

const root = join(import.meta.dir, "..");
const crate = join(root, "crates/mirin-metal");
const source = join(root, "packages/metal-host");
const version = crateVersion(await Bun.file(join(crate, "Cargo.toml")).text());

function run(command: string[], cwd: string): string {
  const result = Bun.spawnSync(command, { cwd });
  if (result.exitCode !== 0) throw new Error(result.stderr.toString());
  return result.stdout.toString().trim();
}

async function pack(
  manifest: Record<string, unknown>,
  out: string,
  fill: (folder: string) => Promise<void> | void,
): Promise<void> {
  const folder = mkdtempSync(join(tmpdir(), "mirin-host-"));
  try {
    await Bun.write(join(folder, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
    copyFileSync(join(root, "LICENSE"), join(folder, "LICENSE"));
    await fill(folder);
    mkdirSync(out, { recursive: true });
    const npm = process.platform === "win32" ? "npm.cmd" : "npm";
    const packed = [npm, "pack", folder, "--ignore-scripts", "--silent", "--pack-destination"];
    console.log(run([...packed, resolve(out)], folder));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

async function platform(name: string | undefined, binary: string, out: string): Promise<void> {
  const target = parseTarget(name);
  const metadata = ["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform"];
  const triple = /^host: (.+)$/m.exec(run(["rustc", "-vV"], crate))?.[1];
  if (!triple) throw new Error("rustc names no host triple");
  const licenses = await crateLicenses(JSON.parse(run([...metadata, triple], crate)));
  await pack(platformManifest(target, version), out, async (folder) => {
    const host = join(folder, binaryName(target));
    copyFileSync(binary, host);
    chmodSync(host, 0o755);
    await Bun.write(join(folder, "THIRD-PARTY-LICENSES.txt"), licenses);
  });
}

async function release(name: string): Promise<Release | undefined> {
  const response = await fetch(`https://registry.npmjs.org/${name.replace("/", "%2f")}`);
  if (response.status === 404) return undefined;
  if (!response.ok) throw new Error(`npm returned ${response.status} for ${name}`);
  const data = (await response.json()) as {
    versions: Record<string, unknown>;
    "dist-tags": Record<string, string>;
  };
  return { versions: Object.keys(data.versions), next: data["dist-tags"].next };
}

const [command, ...args] = Bun.argv.slice(2);
if (command === "needed") {
  const npm = await Promise.all(publishOrder(version).map(({ name }) => release(name)));
  console.log(npm.some((known) => isReleaseNeeded(version, known)));
} else if (command === "platform" && args[1] && args[2]) await platform(args[0], args[1], args[2]);
else if (command === "main" && args[0]) {
  const manifest = await Bun.file(join(source, "package.json")).text();
  await pack(mainManifest(manifest, version), args[0], (folder) => {
    cpSync(join(source, "src"), join(folder, "src"), { recursive: true });
    copyFileSync(join(source, "README.md"), join(folder, "README.md"));
  });
} else if (command === "ready" && args[0]) {
  for (const { name, file } of publishOrder(version)) {
    const npm = await release(name);
    // Rust builds differ from run to run, so a published version is left alone, not compared.
    if (npm && publication(version, npm.versions, "next", npm.next) === "compare") continue;
    const archive = join(args[0], file);
    if (!existsSync(archive)) throw new Error(`${name}@${version} was not built`);
    console.log(archive);
  }
} else throw new Error(`Expected needed, platform, main or ready for ${HOST}`);
