// Run from the repository root. CI passes the merge base so one bump covers all commits in a PR.
import { readFileSync } from "node:fs";
import { checkCandidate, libraries } from "./prepare-library-release.ts";

const base = Bun.argv[2];

function git(...args: string[]): string {
  const result = Bun.spawnSync(["git", ...args]);
  if (result.exitCode !== 0) throw new Error(result.stderr.toString());
  return result.stdout.toString().trim();
}

function libraryChanged(dir: string, base: string): boolean {
  const paths = ["src", "package.json", "LICENSE", "README.md"];
  return git("diff", "--name-only", base, "--", ...paths.map((path) => `${dir}/${path}`)) !== "";
}

function checkBump(dir: string, version: string, ref: string): void {
  const file = `${dir}/package.json`;
  if (!git("ls-tree", ref, "--", file)) return; // New package.
  if (!libraryChanged(dir, ref)) return;
  const previous = JSON.parse(git("show", `${ref}:${file}`)).version;
  if (Bun.semver.order(version, previous) <= 0)
    throw new Error(`${dir} changed. Bump ${previous} and update consumer pins before merging.`);
}

const versions = new Map<string, string>();
const files = libraries.map((name) => `packages/${name}/package.json`);
for (const library of libraries) {
  const file = `packages/${library}/package.json`;
  const manifest = readFileSync(file, "utf8");
  const { name, version } = JSON.parse(manifest);
  checkCandidate(library, manifest);
  if (!Bun.semver.satisfies(version, version))
    throw new Error(`${file} has invalid version ${version}`);
  versions.set(name, version);
  if (base) checkBump(`packages/${library}`, version, base);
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
