/**
 * A checkbox: checked, unchecked, or indeterminate (some of a group). A
 * press checks it (an indeterminate one becomes checked). Inside a `Field`,
 * pressing the label toggles it; inside a `Form`, a named checkbox submits
 * its `value` ("on") while checked.
 *
 *   <Checkbox.Root checked={done} onCheckedChange={setDone}>
 *     <Checkbox.Indicator><Svg markup={CHECK} size={12} /></Checkbox.Indicator>
 *   </Checkbox.Root>
 */

import { fieldRelations, useFieldControl, useFormValue } from "../behaviors/field.tsx";
import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";

export type CheckedState = boolean | "indeterminate";

export interface CheckboxOptions {
  checked?: CheckedState;
  defaultChecked?: CheckedState;
  onCheckedChange?: (checked: CheckedState, details: ChangeDetails) => void;
  disabled?: boolean;
  required?: boolean;
  /** Submitted with a form while checked. */
  name?: string;
  value?: string;
}

export const checkedName = (checked: CheckedState): string =>
  checked === "indeterminate" ? "indeterminate" : checked ? "checked" : "unchecked";

export const checkboxPrimitive = definePrimitive({
  name: "checkbox",
  options: {
    checked: "value",
    defaultChecked: "value",
    onCheckedChange: "callback",
    disabled: "boolean",
    required: "boolean",
    name: "string",
    value: "string",
  },
  state: (options: CheckboxOptions) => ({
    checked: options.checked ?? options.defaultChecked ?? (false as CheckedState),
    initial: options.defaultChecked ?? (false as CheckedState),
    disabled: options.disabled ?? false,
    required: options.required ?? false,
    name: options.name,
    value: options.value ?? "on",
  }),
  sync: (options) => ({
    ...(options.checked === undefined ? {} : { checked: options.checked }),
    disabled: options.disabled ?? false,
    required: options.required ?? false,
    name: options.name,
    value: options.value ?? "on",
  }),
  api: (context) => ({
    toggle: (event?: unknown) => {
      const { checked, disabled } = context.state();
      if (disabled) return;
      context.change("checked", checked !== true, { reason: "press", event });
    },
    reset: () => context.change("checked", context.state().initial, { reason: "reset" }),
  }),
}).parts({
  root: (state, api) => {
    const field = useFieldControl(() => api.toggle());
    const disabled = state.disabled || (field?.disabled ?? false);
    const invalid = field?.invalid ?? false;
    useFormValue(state.name, state.checked === true ? state.value : undefined, api.reset);
    return {
      props: {
        focusable: !disabled,
        accessibilityRole: "checkbox",
        accessibilityState: {
          checked: state.checked === "indeterminate" ? "mixed" : state.checked,
          disabled,
          required: state.required || (field?.required ?? false),
          invalid,
        },
        onPress: disabled ? null : (event: unknown) => api.toggle(event),
        ...fieldRelations(field),
      },
      data: { state: checkedName(state.checked), disabled, invalid },
      control: { disabled },
    };
  },
  indicator: (state) => ({
    element: state.checked === false ? "hidden" : "view",
    data: { state: checkedName(state.checked) },
  }),
});

export const Checkbox = createParts(checkboxPrimitive);
