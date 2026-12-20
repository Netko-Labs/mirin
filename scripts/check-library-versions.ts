// Run from the repository root. CI passes the merge base so one bump covers all commits in a PR.
import { readFileSync } from "node:fs";

const libraries = ["metal", "metal-ui"];
const base = Bun.argv[2];

function git(...args: string[]): string {
  const result = Bun.spawnSync(["git", ...args]);
  if (result.exitCode !== 0) throw new Error(result.stderr.toString());
  return result.stdout.toString().trim();
}

function checkBump(dir: string, version: string, ref: string): void {
  const file = `${dir}/package.json`;
  if (!git("ls-tree", ref, "--", file)) return; // New package.
  const changed = git(
    "diff",
    "--name-only",
    ref,
    "--",
    file,
    `${dir}/src`,
    `${dir}/manifest.schema.json`,
    `${dir}/LICENSE`,
  );
  if (!changed) return;
  const previous = JSON.parse(git("show", `${ref}:${file}`)).version;
  if (Bun.semver.order(version, previous) <= 0)
    throw new Error(`${dir} changed. Bump ${previous} and update consumer pins before merging.`);
}

const versions = new Map<string, string>();
const files = libraries.map((name) => `packages/${name}/package.json`);
for (const file of files) {
  const { name, version } = JSON.parse(readFileSync(file, "utf8"));
  if (!Bun.semver.satisfies(version, version))
    throw new Error(`${file} has invalid version ${version}`);
  versions.set(name, version);
  if (base && files.includes(file))
    checkBump(file.slice(0, -"/package.json".length), version, base);
}

for (const file of files) {
  const pkg = JSON.parse(readFileSync(file, "utf8"));
  for (const field of [
    "dependencies",
    "peerDependencies",
    "devDependencies",
    "optionalDependencies",
  ]) {
    for (const [name, spec] of Object.entries(pkg[field] ?? {})) {
      const expected = versions.get(name);
      if (expected && spec !== expected)
        throw new Error(`${file} must pin ${name} to ${expected}, found ${spec}`);
    }
  }
}
