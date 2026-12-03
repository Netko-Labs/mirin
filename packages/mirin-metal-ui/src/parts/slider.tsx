/** @jsxImportSource react */
/**
 * A slider over a range. Press anywhere on the track to set it, or press
 * and drag: Metal keeps sending the pointer to the track until the button
 * lifts. `onValueChange` hears every move; `onValueCommit` hears the value
 * once, when the button lifts (a drag is one write). Tab reaches it and the
 * arrows step it (every step when there are few, else about 5% a press;
 * `StepKeys`); a screen reader adjusts it with increment and decrement.
 *
 *   <Slider.Root value={volume} onValueChange={setVolume} min={0} max={100} step={1}>
 *     <Slider.Track><Slider.Range /></Slider.Track>
 *     <Slider.Thumb />
 *   </Slider.Root>
 *
 * Style the range and thumb from `percent` (0 to 100): `width: \`${percent}%\``.
 */

import type { PointerInfo } from "@mirinjs/metal";
import { useFormValue } from "../behaviors/field.tsx";
import {
  fractionAt,
  fractionOf,
  keyValues,
  nearestIndex,
  type SliderRange,
  valueAt,
} from "../behaviors/slider-math.ts";
import { StepKeys } from "../behaviors/step-keys.tsx";
import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";

export interface SliderOptions {
  value?: number;
  defaultValue?: number;
  onValueChange?: (value: number, details: ChangeDetails) => void;
  /** The value once a drag or a key press is done. */
  onValueCommit?: (value: number) => void;
  min?: number;
  max?: number;
  /** 0 for a value that isn't snapped. */
  step?: number;
  disabled?: boolean;
  orientation?: "horizontal" | "vertical";
  name?: string;
  /** What a screen reader says for a value ("40%"). */
  valueText?: (value: number) => string;
}

const rangeOf = (state: { min: number; max: number; step: number }): SliderRange => ({
  min: state.min,
  max: state.max,
  step: state.step,
});

export const sliderPrimitive = definePrimitive({
  name: "slider",
  options: {
    value: "number",
    defaultValue: "number",
    onValueChange: "callback",
    onValueCommit: "callback",
    min: "number",
    max: "number",
    step: "number",
    disabled: "boolean",
    orientation: "string",
    name: "string",
    valueText: "callback",
  },
  state: (options: SliderOptions) => ({
    value: options.value ?? options.defaultValue ?? options.min ?? 0,
    initial: options.defaultValue ?? options.min ?? 0,
    min: options.min ?? 0,
    max: options.max ?? 100,
    step: options.step ?? 1,
    disabled: options.disabled ?? false,
    orientation: options.orientation ?? "horizontal",
    name: options.name,
    dragging: false,
  }),
  sync: (options) => ({
    ...(options.value === undefined ? {} : { value: options.value }),
    min: options.min ?? 0,
    max: options.max ?? 100,
    step: options.step ?? 1,
    disabled: options.disabled ?? false,
    orientation: options.orientation ?? "horizontal",
    name: options.name,
  }),
  api: (context) => {
    const set = (value: number, reason: string, event?: unknown): void => {
      if (context.state().disabled) return;
      context.change("value", value, { reason, event });
    };
    const commit = (): void => {
      const options = context.options() as SliderOptions;
      options.onValueCommit?.(context.state().value);
    };
    return {
      set,
      commit,
      /** A pointer phase on the track. */
      pointer: (event: PointerInfo) => {
        const state = context.state();
        if (state.disabled || !event.bounds) return;
        const isVertical = state.orientation === "vertical";
        const fraction = isVertical
          ? 1 - fractionAt(event.y, { x: event.bounds.y, width: event.bounds.height })
          : fractionAt(event.x, { x: event.bounds.x, width: event.bounds.width });
        set(valueAt(fraction, rangeOf(state)), "pointer", event);
        if (event.phase === "down") context.set({ dragging: true });
        if (event.phase === "up") {
          context.set({ dragging: false });
          commit();
        }
      },
      /** Step the value by whole key stops (a screen reader's increment, an arrow). */
      nudge: (by: 1 | -1) => {
        const state = context.state();
        const values = keyValues(rangeOf(state));
        const next =
          values[Math.min(Math.max(nearestIndex(values, state.value) + by, 0), values.length - 1)];
        if (next === undefined) return;
        set(next, "keyboard");
        commit();
      },
      reset: () => context.change("value", context.state().initial, { reason: "reset" }),
      /** What a screen reader says for a value, when the app says. */
      text: (value: number): string | undefined =>
        (context.options() as SliderOptions).valueText?.(value),
    };
  },
}).parts({
  root: (state, api) => {
    useFormValue(state.name, String(state.value), api.reset);
    const text = api.text(state.value);
    const values = keyValues(rangeOf(state));
    return {
      props: {
        accessibilityRole: "slider",
        accessibilityValue: {
          min: state.min,
          max: state.max,
          now: state.value,
          ...(text === undefined ? {} : { text }),
        },
        accessibilityState: { disabled: state.disabled, orientation: state.orientation },
        onAccessibilityAction: ({ action }: { action: "increment" | "decrement" }) =>
          api.nudge(action === "increment" ? 1 : -1),
        style: { position: "relative" },
      },
      data: { disabled: state.disabled, orientation: state.orientation, dragging: state.dragging },
      state: { percent: fractionOf(state.value, rangeOf(state)) * 100 },
      append: state.disabled ? null : (
        <StepKeys
          labels={values.map(String)}
          index={nearestIndex(values, state.value)}
          onStep={(index) => {
            const value = values[index];
            if (value === undefined) return;
            api.set(value, "keyboard");
            api.commit();
          }}
          testID="slider-keys"
        />
      ),
    };
  },
  track: (state, api) => ({
    props: { onPointer: (event: PointerInfo) => api.pointer(event) },
    data: { disabled: state.disabled, orientation: state.orientation },
    state: { percent: fractionOf(state.value, rangeOf(state)) * 100 },
  }),
  range: (state) => ({
    data: { orientation: state.orientation },
    state: { percent: fractionOf(state.value, rangeOf(state)) * 100 },
  }),
  thumb: (state) => ({
    data: { disabled: state.disabled, dragging: state.dragging },
    state: { percent: fractionOf(state.value, rangeOf(state)) * 100 },
  }),
});

export const Slider = createParts(sliderPrimitive);
