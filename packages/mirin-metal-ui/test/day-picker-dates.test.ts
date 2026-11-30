import { describe, expect, test } from "bun:test";
import { matches } from "../src/compat/lib/day-picker-dates.ts";

describe("a before/after matcher", () => {
  // The two bounds carry a time of day when they come from `new Date()`.
  const today = new Date(2026, 5, 15, 15, 0);
  const yesterday = new Date(2026, 5, 14, 9, 0);
  const tomorrow = new Date(2026, 5, 16, 9, 0);
  const day = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate());

  test("compares whole days, as each bound alone does", () => {
    // Everything but today: today is neither before today nor after it.
    const matcher = { before: today, after: today };
    expect(matches(day(today), matcher)).toBe(false);
    expect(matches(day(yesterday), matcher)).toBe(true);
    expect(matches(day(tomorrow), matcher)).toBe(true);
    expect(matches(day(today), { before: today })).toBe(false);
  });

  test("between two days leaves both ends out", () => {
    const matcher = { before: tomorrow, after: yesterday };
    expect(matches(day(today), matcher)).toBe(true);
    expect(matches(day(yesterday), matcher)).toBe(false);
    expect(matches(day(tomorrow), matcher)).toBe(false);
  });
});
