import { describe, expect, test } from "bun:test";
import { syncDeps } from "../lib/sync-deps.ts";

const versioned = new Set(["mirinjs", "@mirinjs/cli", "@mirinjs/linux-x64"]);

describe("syncing dependencies at a version bump", () => {
  test("pins the packages the release versions", () => {
    const pkg = {
      dependencies: { mirinjs: "0.1.0", react: "^19.0.0" },
      optionalDependencies: { "@mirinjs/linux-x64": "0.1.0" },
    };
    expect(syncDeps(pkg, versioned, "0.2.0")).toBe(true);
    expect(pkg).toEqual({
      dependencies: { mirinjs: "0.2.0", react: "^19.0.0" },
      optionalDependencies: { "@mirinjs/linux-x64": "0.2.0" },
    });
  });

  test("leaves a package with its own version line alone", () => {
    // @mirinjs/metal is at 0.1.0-alpha.1 while the rest is at alpha.28: pinning
    // it to the release's version names a version that does not exist.
    const pkg = { dependencies: { "@mirinjs/metal": "workspace:*" } };
    expect(syncDeps(pkg, versioned, "0.2.0")).toBe(false);
    expect(pkg.dependencies["@mirinjs/metal"]).toBe("workspace:*");
  });

  test("reports no change when everything already matches", () => {
    expect(syncDeps({ dependencies: { mirinjs: "0.2.0" } }, versioned, "0.2.0")).toBe(false);
    expect(syncDeps({ name: "bare" }, versioned, "0.2.0")).toBe(false);
  });
});
