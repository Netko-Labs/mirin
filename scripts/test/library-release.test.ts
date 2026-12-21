import { expect, test } from "bun:test";
import {
  checkCandidate,
  libraries,
  publication,
  sameContents,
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

test("retry an existing version by comparing its files and never roll back next", () => {
  const older = "0.1.0-alpha.2";
  expect(publication(version, [older], older)).toBe("publish");
  expect(publication(older, [older, version], version)).toBe("compare");
  expect(() => publication(older, [version], version)).toThrow(/move next/);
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
