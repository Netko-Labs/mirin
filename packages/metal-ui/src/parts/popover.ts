/**
 * A popover: a trigger and floating content placed against it, in the
 * window layer. Escape and a press outside close it; the keyboard goes back
 * to the trigger. `modal` keeps Tab inside.
 *
 *   <Popover.Root>
 *     <Popover.Trigger><Text>Share</Text></Popover.Trigger>
 *     <Popover.Content side="bottom" align="start">…<Popover.Close>…</Popover.Close></Popover.Content>
 *   </Popover.Root>
 */

import { useLayer } from "../behaviors/layer.tsx";
import { type Align, type Side, usePosition } from "../behaviors/position.ts";
import { usePresence } from "../behaviors/presence.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import {
  OPEN_OPTIONS,
  openApi,
  openName,
  openState,
  openSync,
  pressTrigger,
} from "./lib/openable.ts";
import type { OpenOptions } from "./popup-options.ts";

export interface PopoverContentOptions {
  side?: Side;
  align?: Align;
  /** Gap from the trigger, px. */
  offset?: number;
  modal?: boolean;
}

export const popoverPrimitive = definePrimitive({
  name: "popover",
  options: OPEN_OPTIONS,
  state: (options: OpenOptions) => openState(options),
  sync: openSync,
  api: (context) => openApi(context),
}).parts(
  {
    root: () => ({ element: "none" }),
    trigger: (state, api) => pressTrigger(state, api),
    content: (state, api, options: PopoverContentOptions) => {
      const presence = usePresence(state.open);
      const layer = useLayer({
        open: state.open,
        modal: options.modal,
        onDismiss: (reason) => api.setOpen(false, { reason }),
        returnFocusTo: api.trigger,
      });
      const position = usePosition({
        anchor: state.anchor,
        side: options.side,
        align: options.align,
        offset: options.offset,
      });
      if (!presence.isMounted) return { element: "hidden" };
      return {
        props: { ...layer.props, ...position.props, style: position.style },
        data: { state: presence.state, side: position.side, align: position.align },
        state: { side: position.side, align: position.align },
        wrap: layer.portal,
      };
    },
    close: (state, api) => ({
      props: {
        focusable: true,
        accessibilityRole: "button",
        onPress: (event: unknown) => api.setOpen(false, { reason: "close", event }),
      },
      data: { state: openName(state.open) },
      control: {},
    }),
  },
  { content: ["side", "align", "offset", "modal"] },
);

export const Popover = createParts(popoverPrimitive);
