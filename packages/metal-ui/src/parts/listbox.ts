/**
 * A list to choose from, in place: one Tab stop, the arrows, Home and End
 * move (Metal's `focusGroup`), a press selects. With multiple selection, ⇧
 * extends a range from the last item pressed and ❖ (or ⌃) toggles one.
 * Typeahead is opt in (`typeahead`): it listens to the window's keys, which
 * an app's own shortcuts then don't get while the list is shown.
 *
 *   <Listbox.Root selectionMode="multiple" value={picked} onValueChange={setPicked}>
 *     {files.map((f) => <Listbox.Item key={f.id} value={f.id} textValue={f.name}>…</Listbox.Item>)}
 *   </Listbox.Root>
 */

import type { Modifiers, WindowKeyInfo } from "@mirinjs/metal";
import { createElement, useContext } from "react";
import { useFormValue } from "../behaviors/field.tsx";
import { useRoving } from "../behaviors/roving.ts";
import { pressSelect, type SelectionMode } from "../behaviors/selection.ts";
import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import { RovingContext } from "./lib/menu-parts.ts";
import { createRegistry, useRegistered } from "./lib/registry.ts";

export interface ListboxOptions {
  value?: readonly string[];
  defaultValue?: readonly string[];
  onValueChange?: (value: readonly string[], details: ChangeDetails) => void;
  selectionMode?: SelectionMode;
  disabled?: boolean;
  typeahead?: boolean;
  orientation?: "horizontal" | "vertical";
  name?: string;
}

export interface ListboxItemOptions {
  value: string;
  /** What typeahead matches; the value when not given. */
  textValue?: string;
  disabled?: boolean;
}

const NO_KEYS: readonly string[] = [];

export const listboxPrimitive = definePrimitive({
  name: "listbox",
  options: {
    value: "value",
    defaultValue: "value",
    onValueChange: "callback",
    selectionMode: "string",
    disabled: "boolean",
    typeahead: "boolean",
    orientation: "string",
    name: "string",
  },
  state: (options: ListboxOptions) => ({
    value: options.value ?? options.defaultValue ?? NO_KEYS,
    initial: options.defaultValue ?? NO_KEYS,
    anchor: null as string | null,
    mode: options.selectionMode ?? "single",
    disabled: options.disabled ?? false,
    typeahead: options.typeahead ?? false,
    orientation: options.orientation ?? "vertical",
    name: options.name,
  }),
  sync: (options) => ({
    ...(options.value === undefined ? {} : { value: options.value }),
    mode: options.selectionMode ?? "single",
    disabled: options.disabled ?? false,
    typeahead: options.typeahead ?? false,
    orientation: options.orientation ?? "vertical",
    name: options.name,
  }),
  api: (context) => {
    const registry = createRegistry();
    return {
      registry,
      press: (key: string, modifiers?: Modifiers, event?: unknown) => {
        const state = context.state();
        if (state.disabled) return;
        const next = pressSelect(
          { selected: state.value, anchor: state.anchor },
          key,
          registry.keys(),
          state.mode,
          modifiers,
        );
        context.set({ anchor: next.anchor });
        context.change("value", next.selected, { reason: "press", event });
      },
      reset: () => context.change("value", context.state().initial, { reason: "reset" }),
    };
  },
}).parts(
  {
    root: (state, api) => {
      const roving = useRoving({ items: api.registry.items, typeahead: state.typeahead });
      useFormValue(state.name, state.value, api.reset);
      return {
        props: {
          ...roving.groupProps,
          accessibilityRole: "listbox",
          accessibilityState: {
            disabled: state.disabled,
            multiselectable: state.mode === "multiple",
            orientation: state.orientation,
          },
          ...(state.typeahead
            ? { onWindowKeyDown: (event: WindowKeyInfo) => roving.onKey(event) }
            : {}),
        },
        data: { disabled: state.disabled, orientation: state.orientation },
        wrap: (element) => createElement(RovingContext.Provider, { value: roving }, element),
      };
    },
    item: (state, api, options: ListboxItemOptions) => {
      const disabled = state.disabled || (options.disabled ?? false);
      useRegistered(api.registry, options.value, options.textValue ?? options.value, disabled);
      const roving = useContext(RovingContext);
      const selected = state.value.includes(options.value);
      const highlighted = roving?.highlighted === options.value;
      return {
        props: {
          ...(roving?.itemProps(options.value) ?? {}),
          focusable: !disabled,
          accessibilityRole: "option",
          accessibilityState: { selected, disabled },
          onPress: disabled
            ? null
            : (event: { modifiers?: Modifiers }) =>
                api.press(options.value, event.modifiers, event),
        },
        data: { state: selected ? "checked" : "unchecked", selected, highlighted, disabled },
        state: { selected, highlighted },
        control: { disabled },
      };
    },
  },
  { item: ["value", "textValue", "disabled"] },
);

export const Listbox = createParts(listboxPrimitive);
