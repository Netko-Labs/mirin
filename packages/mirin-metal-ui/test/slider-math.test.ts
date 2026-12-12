/** From Dashi's `controls-math.test.ts`, with the arithmetic it tests. */
import { describe, expect, test } from "bun:test";
import {
  fractionAt,
  fractionOf,
  keyValues,
  nearestIndex,
  valueAt,
} from "../src/behaviors/slider-math.ts";

const UNIT_RANGE = { min: 0, max: 1, step: 0 };

describe("the slider's arithmetic", () => {
  const range = { min: -1, max: 1, step: 0.05 };
  test("a value's place on the bar, inside 0 to 1", () => {
    expect(fractionOf(0, range)).toBe(0.5);
    expect(fractionOf(5, range)).toBe(1);
    expect(fractionOf(-5, range)).toBe(0);
    expect(fractionOf(3, { min: 2, max: 2, step: 1 })).toBe(0);
  });
  test("a place on the bar snaps to the step, with no float dust", () => {
    expect(valueAt(0.6534, range)).toBe(0.3);
    expect(valueAt(2, range)).toBe(1);
    expect(valueAt(0.5, { min: 100, max: 1000, step: 25 })).toBe(550);
    // A level with no step is left as it is.
    expect(valueAt(0.4321, UNIT_RANGE)).toBe(0.4321);
  });
  test("the pointer holds the thumb's center", () => {
    const bar = { x: 100, width: 218 };
    expect(fractionAt(109, bar, 18)).toBe(0);
    expect(fractionAt(209, bar, 18)).toBe(0.5);
    expect(fractionAt(400, bar, 18)).toBe(1);
    expect(fractionAt(50, { x: 0, width: 10 }, 18)).toBe(0);
  });
  test("the arrows step every step when there are few, else about 5%, end to end", () => {
    expect(keyValues({ min: 0, max: 100, step: 25 })).toEqual([0, 25, 50, 75, 100]);
    const fine = keyValues({ min: 0, max: 100, step: 1 });
    expect(fine).toHaveLength(21);
    expect(fine.slice(0, 3)).toEqual([0, 5, 10]);
    expect(fine.at(-1)).toBe(100);
    const free = keyValues(UNIT_RANGE);
    expect(free).toHaveLength(21);
    expect(free[1]).toBeCloseTo(0.05);
    // A span the stride doesn't divide still ends at the maximum.
    expect(keyValues({ min: 1700, max: 6500, step: 100 })).toEqual([
      ...Array.from({ length: 16 }, (_, i) => 1700 + 300 * i),
      6500,
    ]);
    expect(keyValues({ min: 3, max: 3, step: 1 })).toEqual([3]);
  });
  test("the arrows step on from the notch nearest the value", () => {
    const values = [0, 25, 50, 75, 100];
    expect(nearestIndex(values, 0)).toBe(0);
    expect(nearestIndex(values, 60)).toBe(2);
    expect(nearestIndex(values, 64)).toBe(3);
    expect(nearestIndex(values, 400)).toBe(4);
  });
});
