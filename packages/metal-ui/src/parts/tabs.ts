/**
 * Tabs: a list of triggers (one Tab stop; the arrows, Home and End move,
 * and with automatic activation choose) and the panel of the chosen one.
 * Panels that aren't chosen render nothing.
 *
 *   <Tabs.Root defaultValue="general">
 *     <Tabs.List><Tabs.Trigger value="general"><Text>General</Text></Tabs.Trigger>…</Tabs.List>
 *     <Tabs.Content value="general">…</Tabs.Content>
 *   </Tabs.Root>
 */

import type { ChangeDetails } from "../kernel/controllable.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";

export interface TabsOptions {
  value?: string;
  defaultValue?: string;
  onValueChange?: (value: string, details: ChangeDetails) => void;
  orientation?: "horizontal" | "vertical";
  /** `automatic`: the arrows choose as they move; `manual`: Space or Enter chooses. */
  activation?: "automatic" | "manual";
}

export interface TabOptions {
  value: string;
  disabled?: boolean;
}

export const tabsPrimitive = definePrimitive({
  name: "tabs",
  options: {
    value: "string",
    defaultValue: "string",
    onValueChange: "callback",
    orientation: "string",
    activation: "string",
  },
  state: (options: TabsOptions) => ({
    value: options.value ?? options.defaultValue ?? null,
    orientation: options.orientation ?? "horizontal",
    activation: options.activation ?? "automatic",
  }),
  sync: (options) => ({
    ...(options.value === undefined ? {} : { value: options.value }),
    orientation: options.orientation ?? "horizontal",
    activation: options.activation ?? "automatic",
  }),
  api: (context) => ({
    choose: (value: string, event?: unknown) =>
      context.change("value", value, { reason: "press", event }),
  }),
}).parts(
  {
    root: (state) => ({ data: { orientation: state.orientation } }),
    list: (state) => ({
      props: {
        focusGroup: true,
        ...(state.activation === "automatic" ? { selectsOnFocus: true } : {}),
        accessibilityRole: "tablist",
        accessibilityState: { orientation: state.orientation },
      },
      data: { orientation: state.orientation },
    }),
    trigger: (state, api, options: TabOptions) => {
      const isActive = state.value === options.value;
      const disabled = options.disabled ?? false;
      return {
        props: {
          focusable: !disabled,
          accessibilityRole: "tab",
          accessibilityState: { selected: isActive, disabled },
          onPress: disabled ? null : (event: unknown) => api.choose(options.value, event),
        },
        data: { state: isActive ? "active" : "inactive", disabled, orientation: state.orientation },
        state: { active: isActive },
        control: { disabled },
      };
    },
    content: (state, _api, options: { value: string }) => ({
      element: state.value === options.value ? "view" : "hidden",
      props: { accessibilityRole: "tabpanel" },
      data: { state: "active", orientation: state.orientation },
    }),
  },
  { trigger: ["value", "disabled"], content: ["value"] },
);

export const Tabs = createParts(tabsPrimitive);
