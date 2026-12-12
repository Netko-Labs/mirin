/**
 * A select: a trigger that shows the chosen option, and a popup list of
 * options. The list opens on the chosen option with the keyboard on it;
 * arrows, Home, End and typing move; choosing closes it and the keyboard
 * goes back to the trigger. With `items` given, the arrows also step the
 * closed trigger through the values (Dashi's pop-up button) and the trigger
 * shows the chosen label before the list has ever opened.
 *
 *   <Select.Root value={size} onValueChange={setSize} items={SIZES}>
 *     <Select.Trigger><Select.Value placeholder="Size" /></Select.Trigger>
 *     <Select.Content>
 *       {SIZES.map((s) => <Select.Item key={s.value} value={s.value} textValue={s.label}>…</Select.Item>)}
 *     </Select.Content>
 *   </Select.Root>
 */

import { useContext } from "react";
import { fieldRelations, useFieldControl, useFormValue } from "../behaviors/field.tsx";
import { StepKeys } from "../behaviors/step-keys.tsx";
import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import {
  MENU_CONTENT_OPTIONS,
  menuContent,
  menuLabel,
  menuSeparator,
  RovingContext,
} from "./lib/menu-parts.ts";
import { openApi, openState, pressTrigger } from "./lib/openable.ts";
import { createRegistry, useRegistered } from "./lib/registry.ts";
import type { MenuContentOptions } from "./popup-options.ts";

export interface SelectItemData {
  value: string;
  label: string;
  disabled?: boolean;
}

export interface SelectOptions {
  value?: string | null;
  defaultValue?: string | null;
  onValueChange?: (value: string, details: ChangeDetails) => void;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean, details: ChangeDetails) => void;
  /** The options up front: labels before the list opens, arrows on the closed trigger. */
  items?: readonly SelectItemData[];
  disabled?: boolean;
  name?: string;
}

export interface SelectItemOptions {
  value: string;
  textValue?: string;
  disabled?: boolean;
}

export const selectPrimitive = definePrimitive({
  name: "select",
  options: {
    value: "value",
    defaultValue: "value",
    onValueChange: "callback",
    open: "boolean",
    defaultOpen: "boolean",
    onOpenChange: "callback",
    items: "value",
    disabled: "boolean",
    name: "string",
  },
  state: (options: SelectOptions) => ({
    ...openState(options),
    value: options.value ?? options.defaultValue ?? (null as string | null),
    initial: options.defaultValue ?? null,
    items: options.items,
    disabled: options.disabled ?? false,
    name: options.name,
  }),
  sync: (options) => ({
    ...(options.open === undefined ? {} : { open: options.open }),
    ...(options.value === undefined ? {} : { value: options.value }),
    items: options.items,
    disabled: options.disabled ?? false,
    name: options.name,
  }),
  api: (context) => {
    const registry = createRegistry();
    return {
      ...openApi(context),
      registry,
      register: registry.register,
      items: registry.items,
      choose: (value: string, reason: string, event?: unknown) =>
        context.change("value", value, { reason, event }),
      reset: () => context.change("value", context.state().initial, { reason: "reset" }),
      label: (): string | undefined => {
        const { value, items } = context.state();
        return items?.find((item) => item.value === value)?.label ?? registry.label(value);
      },
    };
  },
}).parts(
  {
    root: () => ({ element: "none" }),
    trigger: (state, api) => {
      const field = useFieldControl(() => api.setOpen(true, { reason: "label" }));
      useFormValue(state.name, state.value ?? undefined, api.reset);
      const base = pressTrigger(state, api, "combobox");
      const items = state.items?.filter((item) => !item.disabled);
      const index = items?.findIndex((item) => item.value === state.value) ?? -1;
      return {
        ...base,
        props: {
          ...base.props,
          ...(state.disabled ? { focusable: false, onPress: null } : {}),
          // With step keys the keyboard is on their stop, not the trigger: it goes back there.
          ...(items ? { focusable: false, ref: null } : {}),
          ...fieldRelations(field),
          style: { position: "relative" },
        },
        data: { ...base.data, disabled: state.disabled, placeholder: state.value === null },
        control: { disabled: state.disabled },
        append:
          items && !state.disabled ? (
            <StepKeys
              labels={items.map((item) => item.label)}
              index={index}
              onStep={(at) => {
                const next = items[at];
                if (next) api.choose(next.value, "keyboard");
              }}
              onActivate={(bounds) => {
                if (bounds) api.setAnchor(bounds);
                api.setOpen(true, { reason: "keyboard" });
              }}
              testID="select-keys"
              coverRef={(handle) => {
                api.trigger.current = (handle as typeof api.trigger.current) ?? null;
              }}
            />
          ) : undefined,
      };
    },
    value: (_state, api, options: { placeholder?: string }) => {
      const label = api.label();
      return {
        data: { placeholder: label === undefined },
        // A bare string, so the part's textStyle (or text-* classes) colors it.
        content: label ?? options.placeholder ?? "",
        state: { label },
      };
    },
    content: (state, api, options: MenuContentOptions) => {
      const result = menuContent(state, api, { initialFocus: state.value ?? "first", ...options });
      return {
        ...result,
        props: { ...result.props, accessibilityRole: "listbox" },
      };
    },
    item: (state, api, options: SelectItemOptions) => {
      const disabled = options.disabled ?? false;
      useRegistered(api.registry, options.value, options.textValue ?? options.value, disabled);
      const roving = useContext(RovingContext);
      const selected = state.value === options.value;
      const highlighted = roving?.highlighted === options.value;
      return {
        props: {
          ...(roving?.itemProps(options.value) ?? {}),
          focusable: !disabled,
          accessibilityRole: "option",
          accessibilityState: { selected, disabled },
          onPress: disabled
            ? null
            : (event: unknown) => {
                api.choose(options.value, "select", event);
                api.setOpen(false, { reason: "select", event });
              },
        },
        data: { state: selected ? "checked" : "unchecked", highlighted, disabled },
        state: { selected, highlighted },
        control: { disabled },
      };
    },
    separator: () => menuSeparator(),
    label: () => menuLabel(),
  },
  {
    value: ["placeholder"],
    content: MENU_CONTENT_OPTIONS,
    item: ["value", "textValue", "disabled"],
  },
);

export const Select = createParts(selectPrimitive);
