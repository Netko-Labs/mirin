import { expect, test } from "bun:test";
import {
  dropLine,
  finishLine,
  putBlock,
  putByte,
  putCount,
  putEnd,
  putString,
  putText,
  startLine,
  textBlock,
} from "../src/lib/line.ts";
import { wireJson } from "../src/lib/wire.ts";

/** What `put` writes, as text. */
function line(put: () => void): string {
  startLine();
  put();
  const written = Buffer.from(finishLine()).toString();
  expect(written.endsWith("\n")).toBe(true);
  return written.slice(0, -1);
}

test("a count is its digits, whatever was counted before", () => {
  const counts = [0, 9, 10, 99, 100, 999, 1000, 9999, 10000, 10001, 99999, 100000, 123456];
  counts.push(9999999, 10000000, 99999999, 100000000, 4294967296, 7, 10007, 7, 20007);
  for (const count of counts) expect(line(() => putCount(count))).toBe(String(count));
  const all: number[] = [];
  for (let count = 0; count < 30000; count += 1) all.push(count);
  const said = line(() => {
    for (const count of all) {
      putCount(count);
      putByte(44);
    }
  });
  expect(said).toBe(`${all.join(",")},`);
});

test("a string is written as JSON writes it", () => {
  const texts = ["", "Open", 'a "quoted" word', "back\\slash", "tab\tnew\nline", "\u007f\u0001"];
  texts.push("日本語", "é", "🎌 flag", "x".repeat(23), "x".repeat(24), "x".repeat(25));
  texts.push(`${"long ".repeat(20)}é`, `${"long ".repeat(20)}"`, "\u2028");
  for (const text of texts) expect(line(() => putString(text))).toBe(JSON.stringify(text));
  // Half a surrogate pair is no text to the host.
  expect(line(() => putString("a\ud83d"))).toBe(wireJson("a\ud83d") as string);
});

test("text keeps every character, short or long", () => {
  const texts = ["", "plain", "naïve", "日本", `${"a".repeat(40)}日本`, "🎌".repeat(30)];
  for (const text of texts) expect(line(() => putText(text))).toBe(text);
});

test("a line grows past any room it had, and starts again from nothing", () => {
  const block = textBlock("0123456789".repeat(100));
  const long = line(() => {
    for (let index = 0; index < 9000; index += 1) {
      putBlock(block);
      putByte(44);
    }
    putEnd();
  });
  expect(long).toHaveLength(9000 * 1001 + 2);
  expect(long.endsWith("89,]}")).toBe(true);
  expect(line(() => putText("next"))).toBe("next");
  dropLine();
  expect(line(() => putCount(12))).toBe("12");
});

test("each writer makes its own room at the end of the buffer", () => {
  const writers: Array<[() => void, string]> = [
    [() => putCount(12345678), "12345678"],
    [() => putCount(3), "3"],
    [() => putEnd(), "]}"],
    [() => putByte(44), ","],
    [() => putString("ab"), '"ab"'],
    [() => putText("日本"), "日本"],
  ];
  for (const [write, said] of writers) {
    for (let left = 0; left < 24; left += 1) {
      dropLine();
      const before = (1 << 14) - left;
      const written = line(() => {
        putBlock(textBlock("x".repeat(before)));
        write();
      });
      expect(written.slice(before)).toBe(said);
    }
  }
});
