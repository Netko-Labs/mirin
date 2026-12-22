import { expect, test } from "bun:test";
import { viewHeadJson } from "../src/lib/view-props.ts";
import { exclusiveZoneLine, wireJson, wireNumber } from "../src/lib/wire.ts";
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

test("a list with an entry that cannot be read is left out whole", () => {
  // Its entries are read by position: `null` in the entry's place is a line
  // the host drops, and the entry taken out would move the rest up a slot.
  const node = { props: { id: "3", gridColumns: [16, Number.NaN, "1fr"], gridRows: [8, "1fr"] } };
  expect(wireJson(node)).toBe('{"props":{"id":"3","gridRows":[8,"1fr"]}}');
  expect(
    wireJson({
      props: {
        tracks: [
          [1, 2],
          [1 / 0, 2],
        ],
        runs: ["a", null],
      },
    }),
  ).toBe('{"props":{}}');
  expect(wireJson([1, Number.NaN])).toBeUndefined();
  // An entry that is an object keeps its place and loses only the field.
  expect(wireJson({ runs: [{ text: "a", size: Number.NaN }, { text: "b" }] })).toBe(
    '{"runs":[{"text":"a"},{"text":"b"}]}',
  );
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

test("the word null in a grid does not serialize every span twice", () => {
  let visits = 0;
  const span = {
    toJSON() {
      visits++;
      return { text: "null" };
    },
  };
  expect(wireJson({ lines: [[span, { text: "nullable" }]] })).toBe(
    '{"lines":[[{"text":"null"},{"text":"nullable"}]]}',
  );
  expect(visits).toBe(1);
});

test("a null value still triggers repair at every JSON boundary", () => {
  expect(wireJson(null)).toBeUndefined();
  expect(wireJson(Number.NEGATIVE_INFINITY)).toBeUndefined();
  for (const list of [[null], [null, 1], [1, null], [1, null, 2]]) {
    expect(wireJson({ text: "null", list })).toBe('{"text":"null"}');
  }
  expect(wireJson({ first: null, text: "null", last: null })).toBe('{"text":"null"}');
  expect(wireJson({ text: "null\udc00" })).toBe('{"text":"null�"}');
});

test("a panel's exclusive zone goes as a whole number, -1 or more, as the host reads it", () => {
  expect(exclusiveZoneLine(42)).toBe('{"exclusiveZone":42}');
  // A bar's height at a text size can come out fractional: the host refuses a fraction.
  expect(exclusiveZoneLine(32.2)).toBe('{"exclusiveZone":32}');
  expect(exclusiveZoneLine(-1)).toBe('{"exclusiveZone":-1}');
  expect(exclusiveZoneLine(-5)).toBe('{"exclusiveZone":-1}');
  expect(exclusiveZoneLine(Number.NaN)).toBe('{"exclusiveZone":0}');
});
