/**
 * One choice of a few: one Tab stop, the arrows move and choose (Metal's
 * `focusGroup` with `selectsOnFocus`), a press chooses. Inside a `Form`, a
 * named group submits its value.
 *
 *   <RadioGroup.Root value={size} onValueChange={setSize}>
 *     <RadioGroup.Item value="s"><RadioGroup.Indicator /><Text>Small</Text></RadioGroup.Item>
 *   </RadioGroup.Root>
 */

import { createContext, createElement, useContext } from "react";
import { useFormValue } from "../behaviors/field.tsx";
import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";

export interface RadioGroupOptions {
  value?: string | null;
  defaultValue?: string | null;
  onValueChange?: (value: string, details: ChangeDetails) => void;
  disabled?: boolean;
  orientation?: "horizontal" | "vertical";
  name?: string;
}

export interface RadioItemOptions {
  value: string;
  disabled?: boolean;
}

/** Whether the enclosing item is the chosen one, for its indicator. */
const ItemContext = createContext(false);

export const radioGroupPrimitive = definePrimitive({
  name: "radio-group",
  options: {
    value: "value",
    defaultValue: "value",
    onValueChange: "callback",
    disabled: "boolean",
    orientation: "string",
    name: "string",
  },
  state: (options: RadioGroupOptions) => ({
    value: options.value ?? options.defaultValue ?? (null as string | null),
    initial: options.defaultValue ?? null,
    disabled: options.disabled ?? false,
    orientation: options.orientation ?? "vertical",
    name: options.name,
  }),
  sync: (options) => ({
    ...(options.value === undefined ? {} : { value: options.value }),
    disabled: options.disabled ?? false,
    orientation: options.orientation ?? "vertical",
    name: options.name,
  }),
  api: (context) => ({
    choose: (value: string, event?: unknown) => {
      if (context.state().disabled) return;
      context.change("value", value, { reason: "press", event });
    },
    reset: () => context.change("value", context.state().initial, { reason: "reset" }),
  }),
}).parts(
  {
    root: (state, api) => {
      useFormValue(state.name, state.value ?? undefined, api.reset);
      return {
        props: {
          focusGroup: true,
          selectsOnFocus: true,
          accessibilityRole: "radiogroup",
          accessibilityState: { disabled: state.disabled, orientation: state.orientation },
        },
        data: { disabled: state.disabled, orientation: state.orientation },
      };
    },
    item: (state, api, options: RadioItemOptions) => {
      const disabled = state.disabled || (options.disabled ?? false);
      const checked = state.value === options.value;
      return {
        props: {
          focusable: !disabled,
          accessibilityRole: "radio",
          accessibilityState: { checked, disabled },
          onPress: disabled ? null : (event: unknown) => api.choose(options.value, event),
        },
        data: { state: checked ? "checked" : "unchecked", disabled },
        state: { checked },
        control: { disabled },
        wrap: (element) => createElement(ItemContext.Provider, { value: checked }, element),
      };
    },
    indicator: () => {
      const checked = useContext(ItemContext);
      return { element: checked ? "view" : "hidden", data: { state: "checked" } };
    },
  },
  { item: ["value", "disabled"] },
);

export const RadioGroup = createParts(radioGroupPrimitive);
