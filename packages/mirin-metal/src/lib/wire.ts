/**
 * Values as the host can read them.
 *
 * The host parses each line strictly, and a line it cannot parse is dropped
 * whole: one `NaN` in a style would lose every other change of that commit.
 * Three things `JSON.stringify` writes are not values to the host: `null` for
 * `NaN` and the infinities, `null` itself where a number is expected, and a
 * lone surrogate's `\ud83d` escape, which is not a Rust string. They are left
 * out (a field the host then takes at its default; a list holding one is left
 * out whole, since its entries are read by position) or replaced (U+FFFD).
 */

// Compact JSON puts a null at the root, after a colon or in a list.
// Token-shaped text such as "[null]" can still take the safe path.
const NULL_VALUE = /^null$|[[:,]null[,\]}]/;

/** `JSON.stringify(value)`, without what the host cannot read. */
export function wireJson(value: unknown): string | undefined {
  const text = JSON.stringify(value);
  if (text === undefined) return text;
  if (text.includes("\\ud") || (text.includes("null") && NULL_VALUE.test(text))) {
    return JSON.stringify(value, wireSafe);
  }
  return text;
}

/**
 * The line that moves a layer surface's exclusive zone (`setExclusiveZone`), as
 * the host reads it: a whole number of px, -1 or more (the host refuses a
 * fraction, and anything under -1); a zone that is no number gives it up (0).
 */
export function exclusiveZoneLine(zone: number): string {
  const whole = Number.isFinite(zone) ? Math.max(-1, Math.round(zone)) : 0;
  return JSON.stringify({ exclusiveZone: whole });
}

/** One number, as its JSON; undefined for one the host cannot read. */
export function wireNumber(value: number): string | undefined {
  return Number.isFinite(value) ? String(value) : undefined;
}

/** A whole number from 0, as the host counts; undefined for one it cannot read. */
export function wireCount(value: number | undefined): number | undefined {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.max(0, Math.floor(value))
    : undefined;
}

function wireSafe(_key: string, value: unknown): unknown {
  // A list is read by position (a grid's tracks, a text's runs), so one with an
  // entry the host cannot read is left out whole: JSON would write `null` in
  // the entry's place, and taking the entry out would move the rest up a slot.
  if (Array.isArray(value)) return value.every(readable) ? value : undefined;
  if (value === null) return undefined;
  if (typeof value === "number") return Number.isFinite(value) ? value : undefined;
  if (typeof value === "string") return value.isWellFormed() ? value : value.toWellFormed();
  return value;
}

/** Whether a list's entry is one the host can read, a list within it too. */
function readable(entry: unknown): boolean {
  if (entry === null || entry === undefined) return false;
  if (Array.isArray(entry)) return entry.every(readable);
  return typeof entry !== "number" || Number.isFinite(entry);
}
