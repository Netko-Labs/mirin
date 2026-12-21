/**
 * A section that opens and closes from a trigger. Its content renders only
 * while open.
 *
 *   <Collapsible.Root>
 *     <Collapsible.Trigger><Text>Advanced</Text></Collapsible.Trigger>
 *     <Collapsible.Content>…</Collapsible.Content>
 *   </Collapsible.Root>
 */

import { usePresence } from "../behaviors/presence.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import { openName, openSync } from "./lib/openable.ts";
import type { OpenOptions } from "./popup-options.ts";

export interface CollapsibleOptions extends OpenOptions {
  disabled?: boolean;
}

export const collapsiblePrimitive = definePrimitive({
  name: "collapsible",
  options: {
    open: "boolean",
    defaultOpen: "boolean",
    onOpenChange: "callback",
    disabled: "boolean",
  },
  state: (options: CollapsibleOptions) => ({
    open: options.open ?? options.defaultOpen ?? false,
    disabled: options.disabled ?? false,
  }),
  sync: (options) => ({ ...openSync(options), disabled: options.disabled ?? false }),
  api: (context) => ({
    toggle: (event?: unknown) => {
      if (context.state().disabled) return;
      context.change("open", !context.state().open, { reason: "press", event });
    },
  }),
}).parts({
  root: (state) => ({ data: { state: openName(state.open), disabled: state.disabled } }),
  trigger: (state, api) => ({
    props: {
      focusable: !state.disabled,
      accessibilityRole: "button",
      accessibilityState: { expanded: state.open, disabled: state.disabled },
      onPress: state.disabled ? null : (event: unknown) => api.toggle(event),
    },
    data: { state: openName(state.open), disabled: state.disabled },
    control: { disabled: state.disabled },
  }),
  content: (state) => {
    const presence = usePresence(state.open);
    return {
      element: presence.isMounted ? "view" : "hidden",
      data: { state: presence.state },
    };
  },
});

export const Collapsible = createParts(collapsiblePrimitive);
