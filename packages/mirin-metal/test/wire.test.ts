import { expect, test } from "bun:test";
import { viewHeadJson } from "../src/lib/view-props.ts";
import { wireJson, wireNumber } from "../src/lib/wire.ts";
import type { ViewProps } from "../src/types.ts";

// The host parses a line strictly and drops one it cannot read, whole: these
// are the values `JSON.stringify` writes that it cannot read.

test("a number that is not finite is left out, not written as null", () => {
  expect(wireNumber(Number.NaN)).toBeUndefined();
  expect(wireNumber(Number.POSITIVE_INFINITY)).toBeUndefined();
  expect(wireNumber(1.5)).toBe("1.5");
  // `done / total` with nothing to do yet.
  const style = { flex: 0 / 0, gap: 1 / 0, padding: 4 } as const;
  expect(viewHeadJson("7", { style }, false)).toBe(
    '{"type":"view","props":{"id":"7","padding":4}}',
  );
});

test("a null where a value goes is left out", () => {
  const style = { padding: null, gap: 2 } as unknown as ViewProps["style"];
  expect(viewHeadJson("7", { style }, false)).toBe('{"type":"view","props":{"id":"7","gap":2}}');
  expect(
    wireJson({ type: "image", props: { src: "a.png", width: Number.NaN, opacity: null } }),
  ).toBe('{"type":"image","props":{"src":"a.png"}}');
});

test("an entry of a list that cannot be read is taken out, not written as null", () => {
  // A replacer that returns undefined for an array's entry gets `null` there.
  const node = { props: { gridColumns: [16, Number.NaN, "1fr", null, [1 / 0, 2]] } };
  expect(wireJson(node)).toBe('{"props":{"gridColumns":[16,"1fr",[2]]}}');
});

test("half of a surrogate pair goes out as the replacement character", () => {
  // A preview cut with `.slice(0, n)` through an emoji.
  const cut = "ok 😀".slice(0, 4);
  expect(wireJson({ type: "text", runs: [cut] })).toBe('{"type":"text","runs":["ok �"]}');
  expect(wireJson("😀")).toBe('"😀"');
});

test("an ordinary line is written as JSON writes it", () => {
  const node = { type: "text", props: { id: "3", size: 14 }, runs: ["null and void", "a\\udb"] };
  expect(wireJson(node)).toBe(JSON.stringify(node));
});
