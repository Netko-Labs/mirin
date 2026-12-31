/** The license texts a binary has to carry for the crates linked into it. */
import { readdirSync } from "node:fs";
import { dirname, join } from "node:path";

// biome-ignore lint/style/useNamingConvention: Cargo's own field names.
type Dep = { pkg: string; dep_kinds: { kind: string | null }[] };
type Metadata = {
  packages: {
    id: string;
    name: string;
    version: string;
    license: string | null;
    repository: string | null;
    authors: string[];
    // biome-ignore lint/style/useNamingConvention: Cargo's own field names.
    manifest_path: string;
  }[];
  resolve: { root: string; nodes: { id: string; deps: Dep[] }[] };
};

/** Ids of the crates the root links, without build and test dependencies. */
export function linked({ resolve }: Pick<Metadata, "resolve">): Set<string> {
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node.deps]));
  const found = new Set<string>();
  const queue = [resolve.root];
  for (let id = queue.pop(); id !== undefined; id = queue.pop()) {
    if (found.has(id)) continue;
    found.add(id);
    for (const { pkg, dep_kinds } of nodes.get(id) ?? [])
      if (dep_kinds.some(({ kind }) => kind === null)) queue.push(pkg);
  }
  return found;
}

export async function crateLicenses(metadata: Metadata): Promise<string> {
  const ids = linked(metadata);
  const texts = new Map<string, string[]>();
  const rows: string[] = [];
  for (const crate of metadata.packages.filter(({ id }) => ids.has(id))) {
    const label = `${crate.name} ${crate.version}`;
    if (!crate.license) throw new Error(`${label} names no license`);
    const credit = [crate.license, crate.authors.join(", "), crate.repository].filter(Boolean);
    rows.push(`${label}\n  ${credit.join("\n  ")}`);
    const folder = dirname(crate.manifest_path);
    for (const file of readdirSync(folder).filter((name) =>
      /^(licen[cs]e|copying|notice|copyright)([-_.].*)?$/i.test(name),
    )) {
      const source = Bun.file(join(folder, file));
      if (!(await source.stat()).isFile()) continue;
      const text = (await source.text()).trim();
      texts.set(text, [...(texts.get(text) ?? []), label]);
    }
  }
  const rule = "=".repeat(80);
  return [
    "Rust crates linked into mirin-metal-host. Crates without a text of their own are\nunder the license named in the list, by the authors named there.",
    rows.join("\n"),
    ...[...texts].map(([text, crates]) => `${rule}\n${crates.join(", ")}\n${rule}\n${text}`),
  ].join("\n\n");
}
