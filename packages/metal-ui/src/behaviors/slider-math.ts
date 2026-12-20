/**
 * A slider's arithmetic: where a pointer is on the track, the value it
 * stands for (snapped to the step, so a setting is never saved as
 * 0.30000000000000004), and the values the arrow keys step through. From
 * Dashi's `slider-math.ts`.
 */

export interface SliderRange {
  min: number;
  max: number;
  /** 0 for a value that isn't snapped (a level from 0 to 1). */
  step: number;
}

/** Where `value` sits on the track, 0 to 1. */
export function fractionOf(value: number, { min, max }: SliderRange): number {
  if (max <= min) return 0;
  return Math.min(Math.max((value - min) / (max - min), 0), 1);
}

/** Decimal places a step needs (0.05 → 2). */
function places(step: number): number {
  const text = String(step);
  const dot = text.indexOf(".");
  return dot < 0 ? 0 : text.length - dot - 1;
}

/** The value for a position on the track (0 to 1): snapped to the step, inside the range. */
export function valueAt(fraction: number, range: SliderRange): number {
  const { min, max, step } = range;
  const raw = min + Math.min(Math.max(fraction, 0), 1) * (max - min);
  if (step <= 0) return raw;
  const snapped = min + Math.round((raw - min) / step) * step;
  return Number(Math.min(Math.max(snapped, min), max).toFixed(places(step)));
}

/** A pointer at window pixel `x` over a track with these bounds, as 0 to 1 with the thumb's center under it. */
export function fractionAt(x: number, track: { x: number; width: number }, thumb = 0): number {
  const travel = track.width - thumb;
  if (travel <= 0) return 0;
  return Math.min(Math.max((x - track.x - thumb / 2) / travel, 0), 1);
}

/** At most this many values for the arrows on a slider whose step is fine or free (about 5% a press). */
const KEY_NOTCHES = 21;

/**
 * The values the arrow keys step through: every step when there are few,
 * else a whole number of steps about 5% of the track apart; a free slider
 * (step 0) goes in 5%. Always from the minimum to the maximum.
 */
export function keyValues(range: SliderRange): number[] {
  const { min, max, step } = range;
  if (max <= min) return [min];
  const span = max - min;
  const stride =
    step > 0
      ? step * Math.max(1, Math.ceil(span / step / (KEY_NOTCHES - 1)))
      : span / (KEY_NOTCHES - 1);
  const count = Math.floor(span / stride + 1e-9);
  const values = Array.from({ length: count + 1 }, (_, index) =>
    valueAt((index * stride) / span, range),
  );
  if (values.at(-1) !== max) values.push(max);
  return values;
}

/** Where in `values` the one nearest `value` is: the arrows step on from there. */
export function nearestIndex(values: readonly number[], value: number): number {
  let best = 0;
  for (const [index, candidate] of values.entries()) {
    if (Math.abs(candidate - value) < Math.abs((values[best] ?? candidate) - value)) best = index;
  }
  return best;
}
