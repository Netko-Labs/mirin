/**
 * Values as the host can read them.
 *
 * The host parses each line strictly, and a line it cannot parse is dropped
 * whole: one `NaN` in a style would lose every other change of that commit.
 * Three things `JSON.stringify` writes are not values to the host: `null` for
 * `NaN` and the infinities, `null` itself where a number is expected, and a
 * lone surrogate's `\ud83d` escape, which is not a Rust string. They are left
 * out (a field the host then takes at its default) or replaced (U+FFFD).
 */

/** `JSON.stringify(value)`, without what the host cannot read. */
export function wireJson(value: unknown): string | undefined {
  const text = JSON.stringify(value);
  // The common line has neither; only one that might is written again, slowly.
  if (text === undefined || !(text.includes("null") || text.includes("\\ud"))) return text;
  return JSON.stringify(value, wireSafe);
}

/** One number, as its JSON; undefined for one the host cannot read. */
export function wireNumber(value: number): string | undefined {
  return Number.isFinite(value) ? String(value) : undefined;
}

function wireSafe(_key: string, value: unknown): unknown {
  if (value === null) return undefined;
  if (typeof value === "number") return Number.isFinite(value) ? value : undefined;
  if (typeof value === "string") return value.isWellFormed() ? value : value.toWellFormed();
  return value;
}
