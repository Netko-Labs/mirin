/**
 * A combobox: a text field over a list of options. The keyboard stays in
 * the field while the list is open: typing opens it, ↓ and ↑ move the
 * highlight, Return chooses the highlighted option, Escape closes the list.
 * The app filters: it renders only the options that match `inputValue`.
 * `Combobox.Empty` shows when no option is rendered.
 *
 *   <Combobox.Root value={city} onValueChange={setCity} inputValue={query} onInputValueChange={setQuery}>
 *     <Combobox.Input placeholder="City" />
 *     <Combobox.Content>
 *       {matches.map((c) => <Combobox.Item key={c.id} value={c.id} textValue={c.name}>…</Combobox.Item>)}
 *       <Combobox.Empty><Text>No city</Text></Combobox.Empty>
 *     </Combobox.Content>
 *   </Combobox.Root>
 */

import {
  type Bounds,
  TextInput,
  type TextInputProps,
  type TextInputStyle,
  useHostProtocol,
} from "@mirinjs/metal";
import type { ReactElement } from "react";
import { createContext, createElement, useContext } from "react";
import { fieldRelations, useFieldControl, useFormValue } from "../behaviors/field.tsx";
import { type FocusTarget, useLayer } from "../behaviors/layer.tsx";
import { type Align, type Side, usePosition } from "../behaviors/position.ts";
import { usePresence } from "../behaviors/presence.ts";
import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import type { ClassInput } from "../styling/resolve.ts";
import { openApi } from "./lib/openable.ts";
import { createRegistry, useRegistered } from "./lib/registry.ts";

export interface ComboboxOptions {
  value?: string | null;
  defaultValue?: string | null;
  onValueChange?: (value: string, details: ChangeDetails) => void;
  inputValue?: string;
  defaultInputValue?: string;
  onInputValueChange?: (text: string, details: ChangeDetails) => void;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean, details: ChangeDetails) => void;
  disabled?: boolean;
  name?: string;
}

/** The highlighted option, for the items (they are the app's elements). */
const HighlightContext = createContext<string | null>(null);

/** The next enabled key `step` away from `from`, stopping at the ends; from none, the first or last. */
export function stepHighlight(
  items: readonly { key: string; disabled?: boolean }[],
  from: string | null,
  step: 1 | -1,
): string | null {
  const keys = items.filter((item) => !item.disabled).map((item) => item.key);
  if (keys.length === 0) return null;
  const at = from === null ? -1 : keys.indexOf(from);
  if (at < 0) return (step > 0 ? keys[0] : keys.at(-1)) ?? null;
  return keys[Math.min(Math.max(at + step, 0), keys.length - 1)] ?? null;
}

export const comboboxPrimitive = definePrimitive({
  name: "combobox",
  options: {
    value: "value",
    defaultValue: "value",
    onValueChange: "callback",
    inputValue: "string",
    defaultInputValue: "string",
    onInputValueChange: "callback",
    open: "boolean",
    defaultOpen: "boolean",
    onOpenChange: "callback",
    disabled: "boolean",
    name: "string",
  },
  state: (options: ComboboxOptions) => ({
    open: options.open ?? options.defaultOpen ?? false,
    anchor: null as Bounds | null,
    value: options.value ?? options.defaultValue ?? (null as string | null),
    inputValue: options.inputValue ?? options.defaultInputValue ?? "",
    highlighted: null as string | null,
    count: 0,
    /** Bumped to write `inputValue` back over a refused edit (a disabled field). */
    revision: 0,
    disabled: options.disabled ?? false,
    name: options.name,
  }),
  sync: (options) => ({
    ...(options.open === undefined ? {} : { open: options.open }),
    ...(options.value === undefined ? {} : { value: options.value }),
    ...(options.inputValue === undefined ? {} : { inputValue: options.inputValue }),
    disabled: options.disabled ?? false,
    name: options.name,
  }),
  api: (context) => {
    const registry = createRegistry(() => {
      const items = registry.items();
      const { highlighted } = context.state();
      // The highlighted option left the list (filtered out): the first one stands in.
      const kept = items.some((item) => item.key === highlighted && !item.disabled);
      context.set({
        count: items.length,
        ...(kept ? {} : { highlighted: stepHighlight(items, null, 1) }),
      });
    });
    const open = openApi(context);
    return {
      ...open,
      registry,
      field: { current: null as FocusTarget | null },
      type: (text: string) => {
        // A disabled field refuses the edit: the value is written back over it
        // (Metal's TextInput has no `editable` yet).
        if (context.state().disabled) {
          context.set({ revision: context.state().revision + 1 });
          return;
        }
        context.change("inputValue", text, { reason: "type" });
        if (!context.state().open) open.setOpen(true, { reason: "type" });
      },
      move: (step: 1 | -1) => {
        if (!context.state().open) {
          open.setOpen(true, { reason: "keyboard" });
          return;
        }
        context.set({
          highlighted: stepHighlight(registry.items(), context.state().highlighted, step),
        });
      },
      highlight: (key: string) => context.set({ highlighted: key }),
      choose: (key: string | null, reason: string, event?: unknown) => {
        if (key === null || !registry.items().some((item) => item.key === key && !item.disabled))
          return;
        context.change("value", key, { reason, event });
        context.change("inputValue", registry.label(key) ?? key, { reason });
        open.setOpen(false, { reason });
      },
    };
  },
}).parts(
  {
    root: (state, api) => ({
      props: { onLayout: (bounds: Bounds) => api.setAnchor(bounds) },
      data: { state: state.open ? "open" : "closed", disabled: state.disabled },
      wrap: (element) =>
        createElement(HighlightContext.Provider, { value: state.highlighted }, element),
    }),
    input: (state, api) => {
      const field = useFieldControl(() => api.field.current?.focus?.({ visible: true }));
      useFormValue(state.name, state.value ?? undefined);
      return {
        as: TextInput as unknown as (props: Record<string, unknown>) => null,
        props: {
          value: state.inputValue,
          valueRevision: state.revision,
          ref: (handle: unknown) => {
            api.field.current = handle as FocusTarget | null;
          },
          onChangeText: (text: string) => api.type(text),
          onKeyPress: (key: "Escape" | "ArrowUp" | "ArrowDown") => {
            if (key === "Escape") api.setOpen(false, { reason: "escape" });
            else api.move(key === "ArrowDown" ? 1 : -1);
          },
          onSubmitEditing: () => api.choose(state.highlighted, "keyboard"),
          accessibilityRole: "combobox",
          accessibilityState: { expanded: state.open, disabled: state.disabled },
          ...fieldRelations(field),
        },
        data: { state: state.open ? "open" : "closed", disabled: state.disabled },
      };
    },
    content: (state, api, options: { side?: Side; align?: Align; offset?: number }) => {
      const presence = usePresence(state.open);
      // A press on an option leaves the keyboard in the field, where a host can.
      const keepsFocus = useHostProtocol()?.keepsFocus === true;
      const layer = useLayer({
        open: state.open,
        onDismiss: (reason) => api.setOpen(false, { reason }),
        // The keyboard never left the field.
        returnFocusTo: null,
      });
      const position = usePosition({
        anchor: state.anchor,
        side: options.side,
        align: options.align,
        offset: options.offset,
      });
      if (!presence.isMounted) return { element: "hidden" };
      return {
        props: {
          occlude: true,
          ...(keepsFocus ? { keepsFocus: true } : {}),
          ...position.props,
          accessibilityRole: "listbox",
          style: { ...position.style, ...(state.anchor ? { minWidth: state.anchor.width } : {}) },
        },
        data: { state: presence.state, side: position.side, align: position.align },
        wrap: layer.portal,
      };
    },
    item: (state, api, options: { value: string; textValue?: string; disabled?: boolean }) => {
      const disabled = options.disabled ?? false;
      useRegistered(api.registry, options.value, options.textValue ?? options.value, disabled);
      const highlighted = useContext(HighlightContext) === options.value;
      const selected = state.value === options.value;
      return {
        props: {
          accessibilityRole: "option",
          accessibilityState: { selected, disabled },
          onHoverChange: (hovered: boolean) => {
            if (hovered && !disabled) api.highlight(options.value);
          },
          onPress: disabled ? null : (event: unknown) => api.choose(options.value, "press", event),
        },
        data: { highlighted, state: selected ? "checked" : "unchecked", disabled },
        state: { highlighted, selected },
        control: { disabled },
      };
    },
    empty: (state) => ({ element: state.count === 0 ? "view" : "hidden" }),
  },
  { content: ["side", "align", "offset"], item: ["value", "textValue", "disabled"] },
);

const parts = createParts(comboboxPrimitive);

/** The field takes Metal's field props (`placeholder`, `autoFocus`, …) besides a part's styling. */
type ComboboxInput = (
  props: Omit<
    TextInputProps,
    "value" | "onChangeText" | "onKeyPress" | "onSubmitEditing" | "style"
  > & {
    style?: TextInputStyle | ((state: { open: boolean; disabled: boolean }) => TextInputStyle);
    className?: ClassInput<{ open: boolean; disabled: boolean }>;
  },
) => ReactElement | null;

export const Combobox = { ...parts, Input: parts.Input as unknown as ComboboxInput };
