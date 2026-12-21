import { expect, test } from "bun:test";
import {
  checkCandidate,
  libraries,
  publication,
  sameContents,
  tagFor,
} from "../prepare-library-release.ts";

const version = "0.1.0-alpha.3";
const manifest = (changes: Record<string, unknown> = {}): string =>
  JSON.stringify({
    name: "@mirinjs/metal",
    version,
    publishConfig: { access: "public", tag: "next" },
    ...changes,
  });

test("only public prereleases on the expected line can reach next", () => {
  expect(checkCandidate("metal", manifest())).toBe(version);
  const publishConfig = { access: "public", tag: "next", registry: "https://example.com" };
  expect(() => checkCandidate("metal", manifest({ publishConfig }))).toThrow();
  expect(() => checkCandidate("metal", manifest({ private: true }))).toThrow();
  expect(() => checkCandidate("metal", manifest({ version: "1.0.0" }))).toThrow();
  expect(() => checkCandidate("metal", manifest({ version: "1.0.0-rc.1" }))).toThrow();
  expect(() => checkCandidate("metal", manifest({ name: "@other/pkg" }))).toThrow();
  expect(() =>
    checkCandidate("metal", manifest({ publishConfig: { access: "public", tag: "latest" } })),
  ).toThrow();
});

test("dependencies precede consumers and private packages stay out", () => {
  expect(libraries).toEqual(["metal", "metal-ui"]);
});

test("main owns next and each Dashi branch owns its own tag", () => {
  expect(tagFor("main")).toBe("next");
  expect(tagFor("dashi-0.10")).toBe("dashi-0.10");
  for (const branch of ["dashi-0.10-fix", "integrate-yuzu-nexus", "latest", ""])
    expect(() => tagFor(branch)).toThrow();
});

test("retry an existing version by comparing its files and never roll back a tag", () => {
  const older = "0.1.0-alpha.2";
  expect(publication(version, [older], "next", older)).toBe("publish");
  expect(publication(older, [older, version], "next", version)).toBe("compare");
  expect(() => publication(older, [version], "next", version)).toThrow(/move next/);
  expect(publication(older, [version], "dashi-0.10", undefined)).toBe("publish");
});

test("compare all packed files independent of archive order", async () => {
  const pkg = { "package/package.json": manifest() };
  const src = { "package/src/main.ts": "export const answer = 42;" };
  const a = await new Bun.Archive({ ...pkg, ...src }).bytes();
  expect(await sameContents(a, await new Bun.Archive({ ...src, ...pkg }).bytes())).toBe(true);
  expect(await sameContents(a, await new Bun.Archive(pkg).bytes())).toBe(false);
  expect(
    await sameContents(
      a,
      await new Bun.Archive({ ...pkg, "package/src/main.ts": "changed" }).bytes(),
    ),
  ).toBe(false);
});
