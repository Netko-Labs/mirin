/**
 * A field ties a label, a control, a description and an error together:
 * pressing the label activates the control (a checkbox toggles, an input
 * takes the keyboard); `invalid`, `required`, `disabled` and `readOnly` reach
 * the control; the error shows only while the field is invalid and is
 * announced when it appears.
 *
 * A form collects its named controls' values: `Form.Submit` hands
 * `onSubmit` a `FormData`; `Form.Reset` puts every control back.
 *
 *   <Form.Root onSubmit={(data) => save(data.get("email"))}>
 *     <Field.Root invalid={!valid} required>
 *       <Field.Label><Text>Email</Text></Field.Label>
 *       <Input name="email" />
 *       <Field.Error><Text>Enter an address</Text></Field.Error>
 *     </Field.Root>
 *     <Form.Submit><Text>Save</Text></Form.Submit>
 *   </Form.Root>
 */

import { createElement } from "react";
import { FieldProvider, FormProvider, useField, useForm } from "../behaviors/field.tsx";
import { createParts, definePrimitive } from "../kernel/index.ts";

export interface FieldOptions {
  invalid?: boolean;
  required?: boolean;
  disabled?: boolean;
  readOnly?: boolean;
}

const flagsOf = (options: FieldOptions) => ({
  invalid: options.invalid ?? false,
  required: options.required ?? false,
  disabled: options.disabled ?? false,
  readOnly: options.readOnly ?? false,
});

export const fieldPrimitive = definePrimitive({
  name: "field",
  options: { invalid: "boolean", required: "boolean", disabled: "boolean", readOnly: "boolean" },
  state: (options: FieldOptions) => flagsOf(options),
  sync: (options) => flagsOf(options),
  api: () => ({}),
}).parts({
  root: (state) => ({
    data: { invalid: state.invalid, required: state.required, disabled: state.disabled },
    wrap: (element) => createElement(FieldProvider, { flags: state }, element),
  }),
  label: (state) => {
    const field = useField();
    return {
      props: {
        onPress: () => field?.activate(),
        ...(field ? { nativeID: field.labelId } : {}),
      },
      data: { invalid: state.invalid, required: state.required, disabled: state.disabled },
    };
  },
  description: () => {
    const field = useField();
    return { props: field ? { nativeID: field.descriptionId } : {} };
  },
  error: (state) => {
    const field = useField();
    return {
      element: state.invalid ? "view" : "hidden",
      props: {
        accessibilityLiveRegion: "polite",
        ...(field ? { nativeID: field.errorId } : {}),
      },
      data: { invalid: true },
    };
  },
});

export const Field = createParts(fieldPrimitive);

export interface FormOptions {
  onSubmit?: (data: FormData) => void;
  onReset?: () => void;
}

export const formPrimitive = definePrimitive({
  name: "form",
  options: { onSubmit: "callback", onReset: "callback" },
  state: (_options: FormOptions) => ({}),
  api: (context) => ({ options: () => context.options() }),
}).parts({
  root: (_state, api) => ({
    wrap: (element) =>
      createElement(
        FormProvider,
        {
          onSubmit: (data: FormData) => api.options().onSubmit?.(data),
          onReset: () => api.options().onReset?.(),
        },
        element,
      ),
  }),
  submit: () => {
    const form = useForm();
    return {
      props: { focusable: true, accessibilityRole: "button", onPress: () => form?.submit() },
      control: {},
    };
  },
  reset: () => {
    const form = useForm();
    return {
      props: { focusable: true, accessibilityRole: "button", onPress: () => form?.reset() },
      control: {},
    };
  },
});

export const Form = createParts(formPrimitive);
