/**
 * An on/off switch with a thumb. `data-state` is `checked` or `unchecked`
 * on both parts, so either can be styled from it; a screen reader hears a
 * switch and its state.
 */

import type { ChangeDetails } from "../kernel/controllable.ts";
import { createHook, createParts, definePrimitive } from "../kernel/index.ts";

export interface SwitchOptions {
  checked?: boolean;
  defaultChecked?: boolean;
  onCheckedChange?: (checked: boolean, details: ChangeDetails) => void;
  disabled?: boolean;
}

const stateName = (checked: boolean): string => (checked ? "checked" : "unchecked");

export const switchPrimitive = definePrimitive({
  name: "switch",
  options: {
    checked: "boolean",
    defaultChecked: "boolean",
    onCheckedChange: "callback",
    disabled: "boolean",
  },
  state: (options: SwitchOptions) => ({
    checked: options.checked ?? options.defaultChecked ?? false,
    disabled: options.disabled ?? false,
  }),
  sync: (options) => ({
    ...(options.checked === undefined ? {} : { checked: options.checked }),
    disabled: options.disabled ?? false,
  }),
  api: (context) => ({
    toggle: (event?: unknown) => {
      if (context.state().disabled) return;
      context.change("checked", !context.state().checked, { reason: "press", event });
    },
  }),
}).parts({
  root: (state, api) => ({
    props: {
      focusable: !state.disabled,
      accessibilityRole: "switch",
      accessibilityState: { checked: state.checked, disabled: state.disabled },
      onPress: state.disabled ? null : (event: unknown) => api.toggle(event),
    },
    data: { state: stateName(state.checked), disabled: state.disabled },
    control: { disabled: state.disabled },
  }),
  thumb: (state) => ({ data: { state: stateName(state.checked), disabled: state.disabled } }),
});

/** `<Switch.Root checked={on} onCheckedChange={setOn}><Switch.Thumb /></Switch.Root>` */
export const Switch = createParts(switchPrimitive);
export const useSwitch = createHook(switchPrimitive);
