/**
 * A two-state button (bold, mute, pin): pressing flips `pressed`. Its
 * `data-state` is `on` or `off`; a screen reader hears it as pressed or not.
 */

import type { ChangeDetails } from "../kernel/controllable.ts";
import { createHook, createParts, definePrimitive } from "../kernel/index.ts";

export interface ToggleOptions {
  pressed?: boolean;
  defaultPressed?: boolean;
  onPressedChange?: (pressed: boolean, details: ChangeDetails) => void;
  disabled?: boolean;
}

export const togglePrimitive = definePrimitive({
  name: "toggle",
  options: {
    pressed: "boolean",
    defaultPressed: "boolean",
    onPressedChange: "callback",
    disabled: "boolean",
  },
  state: (options: ToggleOptions) => ({
    on: options.pressed ?? options.defaultPressed ?? false,
    disabled: options.disabled ?? false,
  }),
  sync: (options) => ({
    ...(options.pressed === undefined ? {} : { on: options.pressed }),
    disabled: options.disabled ?? false,
  }),
  api: (context) => ({
    toggle: (event?: unknown) => {
      if (context.state().disabled) return;
      context.change("on", !context.state().on, { reason: "press", event });
    },
  }),
}).parts({
  root: (state, api) => ({
    props: {
      focusable: !state.disabled,
      accessibilityRole: "button",
      accessibilityState: { pressed: state.on, disabled: state.disabled },
      onPress: state.disabled ? null : (event: unknown) => api.toggle(event),
    },
    data: { state: state.on ? "on" : "off", disabled: state.disabled },
    control: { disabled: state.disabled },
  }),
});

const parts = createParts(togglePrimitive);

/** `<Toggle pressed={bold} onPressedChange={setBold}>B</Toggle>`; style reads `on`. */
export const Toggle = parts.Root;
export const useToggle = createHook(togglePrimitive);
