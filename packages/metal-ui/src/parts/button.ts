/**
 * A button: Tab reaches it, Space or Enter and the pointer press it, a
 * screen reader reads it as a button. Disabled drops the app's `onPress`.
 * Style it with `pressed`, `hovered`, `focusVisible` and `disabled`.
 */

import { createParts, definePrimitive } from "../kernel/index.ts";

export interface ButtonOptions {
  disabled?: boolean;
}

export const buttonPrimitive = definePrimitive({
  name: "button",
  options: { disabled: "boolean" },
  state: (options: ButtonOptions) => ({ disabled: options.disabled ?? false }),
  sync: (options) => ({ disabled: options.disabled ?? false }),
  api: () => ({}),
}).parts({
  root: (state) => ({
    props: {
      focusable: !state.disabled,
      accessibilityRole: "button",
      accessibilityState: { disabled: state.disabled },
      ...(state.disabled ? { onPress: null } : {}),
    },
    data: { disabled: state.disabled },
    control: { disabled: state.disabled },
  }),
});

const parts = createParts(buttonPrimitive);

/** `<Button onPress={save} style={({ pressed }) => …}>Save</Button>` */
export const Button = parts.Root;
