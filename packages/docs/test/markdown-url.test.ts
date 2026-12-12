import { expect, test } from "bun:test";
import { decodeMarkdownUrl, encodeMarkdownUrl } from "../src/shared/markdown-url";

test("the docs index has a Markdown file and no page slug", () => {
  expect(encodeMarkdownUrl([])).toBe("/docs/index.md");
  expect(decodeMarkdownUrl(["index.md"])).toEqual([]);
  expect(decodeMarkdownUrl([])).toEqual([]);
});

test("nested pages keep their segments and only the last extension is removed", () => {
  const slugs = ["guides", "version.1"];
  expect(encodeMarkdownUrl(slugs, "es")).toBe("/es/docs/guides/version.1.md");
  expect(decodeMarkdownUrl(["guides", "version.1.md"])).toEqual(slugs);
  expect(decodeMarkdownUrl(["guides", "index.md"])).toEqual(["guides", "index"]);
  expect(slugs).toEqual(["guides", "version.1"]);
});
