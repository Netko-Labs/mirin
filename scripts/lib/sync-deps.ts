/** The dependency fields a release keeps in step. */
const DEP_FIELDS = ["dependencies", "devDependencies", "optionalDependencies"] as const;

type Manifest = Record<string, unknown>;

/**
 * Point a manifest's dependencies on the packages a release versions together at
 * `range`. Returns whether anything changed.
 *
 * Only the packages in `versioned` are touched: a package with a version line of
 * its own (`@mirinjs/metal`) would otherwise be pinned to a version of it that
 * was never published.
 */
export function syncDeps(pkg: Manifest, versioned: ReadonlySet<string>, range: string): boolean {
  let changed = false;
  for (const field of DEP_FIELDS) {
    const deps = pkg[field];
    if (typeof deps !== "object" || deps === null) continue;
    const entries = deps as Record<string, unknown>;
    for (const dep of Object.keys(entries)) {
      if (!versioned.has(dep) || entries[dep] === range) continue;
      entries[dep] = range;
      changed = true;
    }
  }
  return changed;
}
