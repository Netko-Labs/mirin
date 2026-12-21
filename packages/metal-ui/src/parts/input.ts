/**
 * A text field (Metal's `TextInput`) with a value the app may own, field
 * flags (`invalid`, `required`, `disabled`, `readOnly`, from its `Field`
 * too) as `data-*` attributes, and a form value under its `name`. Pressing
 * its field's label gives it the keyboard. `Textarea` is the same, on
 * several lines.
 *
 *   <Input value={name} onValueChange={setName} placeholder="Name" style={…} />
 */

import { TextInput, type TextInputProps, type TextInputStyle } from "@mirinjs/metal";
import type { ReactElement } from "react";
import { useRef } from "react";
import { fieldRelations, useFieldControl, useFormValue } from "../behaviors/field.tsx";
import type { FocusTarget } from "../behaviors/layer.tsx";
import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import type { ClassInput } from "../styling/resolve.ts";

export interface InputOptions {
  value?: string;
  defaultValue?: string;
  onValueChange?: (value: string, details: ChangeDetails) => void;
  disabled?: boolean;
  readOnly?: boolean;
  invalid?: boolean;
  required?: boolean;
  name?: string;
}

function inputPrimitive(name: string, multiline: boolean) {
  return definePrimitive({
    name,
    options: {
      value: "string",
      defaultValue: "string",
      onValueChange: "callback",
      disabled: "boolean",
      readOnly: "boolean",
      invalid: "boolean",
      required: "boolean",
      name: "string",
    },
    state: (options: InputOptions) => ({
      value: options.value ?? options.defaultValue ?? "",
      initial: options.defaultValue ?? "",
      disabled: options.disabled ?? false,
      readOnly: options.readOnly ?? false,
      invalid: options.invalid ?? false,
      required: options.required ?? false,
      name: options.name,
      focused: false,
    }),
    sync: (options) => ({
      ...(options.value === undefined ? {} : { value: options.value }),
      disabled: options.disabled ?? false,
      readOnly: options.readOnly ?? false,
      invalid: options.invalid ?? false,
      required: options.required ?? false,
      name: options.name,
    }),
    api: (context) => ({
      type: (text: string, refused: boolean) => {
        if (!refused) context.change("value", text, { reason: "type" });
      },
      focused: (focused: boolean) => context.set({ focused }),
      reset: () => context.change("value", context.state().initial, { reason: "reset" }),
    }),
  }).parts({
    root: (state, api) => {
      const handle = useRef<FocusTarget | null>(null);
      const field = useFieldControl(() => handle.current?.focus?.({ visible: true }));
      useFormValue(state.name, state.value, api.reset);
      const disabled = state.disabled || (field?.disabled ?? false);
      const readOnly = state.readOnly || (field?.readOnly ?? false);
      const invalid = state.invalid || (field?.invalid ?? false);
      const required = state.required || (field?.required ?? false);
      return {
        as: TextInput as unknown as (props: Record<string, unknown>) => null,
        props: {
          value: state.value,
          readOnly: disabled || readOnly,
          multiline,
          ref: (value: unknown) => {
            handle.current = value as FocusTarget | null;
          },
          onChangeText: (text: string) => api.type(text, disabled || readOnly),
          onFocusChange: ({ focused }: { focused: boolean }) => api.focused(focused),
          accessibilityState: { disabled, invalid, required, readonly: readOnly },
          ...fieldRelations(field),
        },
        data: { disabled, readonly: readOnly, invalid, required, focused: state.focused },
      };
    },
  });
}

export const inputDefinition = inputPrimitive("input", false);
export const textareaDefinition = inputPrimitive("textarea", true);

/** What an input part takes: its options, Metal's field props, and a part's styling. */
export type InputProps = InputOptions &
  Omit<TextInputProps, "value" | "readOnly" | "onChangeText" | "style" | "multiline"> & {
    /** A text field's style (`color`, `placeholderColor`, …), or a function of its state. */
    style?: TextInputStyle | ((state: InputState) => TextInputStyle);
    className?: ClassInput<InputState>;
  };

export interface InputState {
  value: string;
  disabled: boolean;
  readOnly: boolean;
  invalid: boolean;
  required: boolean;
  focused: boolean;
}

type InputPart = (props: InputProps) => ReactElement | null;

export const Input = createParts(inputDefinition).Root as unknown as InputPart;
export const Textarea = createParts(textareaDefinition).Root as unknown as InputPart;
