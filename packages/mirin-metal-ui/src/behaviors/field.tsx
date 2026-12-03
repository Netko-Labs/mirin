/**
 * Fields and forms, without a DOM. A field ties a label, a control, a
 * description and an error together: pressing the label activates the
 * control (a checkbox toggles, an input takes the keyboard), and the
 * field's `invalid`, `required`, `disabled` and `readOnly` reach the control.
 * A form collects the values of its named controls, so submit hands the app
 * a `FormData`, and reset puts them back.
 */

import {
  createContext,
  type ReactElement,
  type ReactNode,
  useContext,
  useEffect,
  useMemo,
  useRef,
} from "react";

export interface FieldFlags {
  invalid: boolean;
  required: boolean;
  disabled: boolean;
  readOnly: boolean;
}

export interface FieldValue extends FieldFlags {
  /** `nativeID`s of the field's label, description and error, for its control's relations. */
  labelId: string;
  descriptionId: string;
  errorId: string;
  /** The control's activation, for its label: set by the control. */
  activate(): void;
  setActivate(activate: (() => void) | null): void;
}

const FieldContext = createContext<FieldValue | null>(null);
let fieldCount = 0;

/**
 * What a control in a field says to a screen reader: named by the field's
 * label, described by its description and, while invalid, its error. Ids
 * no view carries are dropped by the host.
 */
export function fieldRelations(field: FieldValue | null): Record<string, unknown> {
  if (!field) return {};
  return {
    accessibilityLabelledBy: field.labelId,
    accessibilityDescribedBy: field.invalid
      ? [field.descriptionId, field.errorId]
      : field.descriptionId,
  };
}

export function FieldProvider({
  flags,
  children,
}: {
  flags: FieldFlags;
  children?: ReactNode;
}): ReactElement {
  const activate = useRef<(() => void) | null>(null);
  const id = useRef<string | null>(null);
  id.current ??= `field-${++fieldCount}`;
  const base = id.current;
  const { invalid, required, disabled, readOnly } = flags;
  const value = useMemo<FieldValue>(
    () => ({
      invalid,
      required,
      disabled,
      readOnly,
      labelId: `${base}-label`,
      descriptionId: `${base}-description`,
      errorId: `${base}-error`,
      activate: () => activate.current?.(),
      setActivate: (next) => {
        activate.current = next;
      },
    }),
    [invalid, required, disabled, readOnly, base],
  );
  return <FieldContext.Provider value={value}>{children}</FieldContext.Provider>;
}

/** The enclosing field, or null outside one. */
export function useField(): FieldValue | null {
  return useContext(FieldContext);
}

/** A control's part in its field: what a press on the label does. */
export function useFieldControl(activate: () => void): FieldValue | null {
  const field = useField();
  const latest = useRef(activate);
  latest.current = activate;
  useEffect(() => {
    if (!field) return;
    field.setActivate(() => latest.current());
    return () => field.setActivate(null);
  }, [field]);
  return field;
}

/** A named control's value as a form reads it: nothing, one value, or several (a group of checkboxes). */
export type FormEntry = string | readonly string[] | undefined;

interface FormField {
  name: string;
  value(): FormEntry;
  reset?(): void;
}

export interface FormApi {
  submit(): void;
  reset(): void;
  formData(): FormData;
  register(field: FormField): () => void;
}

const FormContext = createContext<FormApi | null>(null);

export function FormProvider({
  onSubmit,
  onReset,
  children,
}: {
  onSubmit?: (data: FormData) => void;
  onReset?: () => void;
  children?: ReactNode;
}): ReactElement {
  const fields = useRef(new Map<symbol, FormField>());
  const handlers = useRef({ onSubmit, onReset });
  handlers.current = { onSubmit, onReset };
  const api = useMemo<FormApi>(() => {
    const formData = (): FormData => {
      const data = new FormData();
      for (const field of fields.current.values()) {
        const value = field.value();
        if (value === undefined) continue;
        for (const item of typeof value === "string" ? [value] : value)
          data.append(field.name, item);
      }
      return data;
    };
    return {
      formData,
      submit: () => handlers.current.onSubmit?.(formData()),
      reset: () => {
        for (const field of fields.current.values()) field.reset?.();
        handlers.current.onReset?.();
      },
      register: (field) => {
        const key = Symbol(field.name);
        fields.current.set(key, field);
        return () => fields.current.delete(key);
      },
    };
  }, []);
  return <FormContext.Provider value={api}>{children}</FormContext.Provider>;
}

export function useForm(): FormApi | null {
  return useContext(FormContext);
}

/** Register a named control's current value (and how to reset it) with the enclosing form. */
export function useFormValue(name: string | undefined, value: FormEntry, reset?: () => void): void {
  const form = useForm();
  const latest = useRef({ value, reset });
  latest.current = { value, reset };
  useEffect(() => {
    if (!form || !name) return;
    return form.register({
      name,
      value: () => latest.current.value,
      reset: () => latest.current.reset?.(),
    });
  }, [form, name]);
}
