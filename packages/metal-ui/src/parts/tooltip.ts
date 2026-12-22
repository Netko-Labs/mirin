/**
 * A tip for a control: it shows after the pointer rests on the trigger for
 * `delay` ms, or at once when the keyboard reaches it, and hides when the
 * pointer leaves, the keyboard moves on, or the trigger is pressed. It is
 * not a layer: it blocks nothing and takes no keys, so the app's shortcuts
 * keep working while it shows.
 */

import { useEffect, useRef } from "react";
import { portalInto, useLayerHost } from "../behaviors/layer-host.tsx";
import { type Align, type Side, usePosition } from "../behaviors/position.ts";
import { usePresence } from "../behaviors/presence.ts";
import { createParts, definePrimitive } from "../kernel/index.ts";
import { openApi, openName, openState, openSync } from "./lib/openable.ts";
import type { OpenOptions } from "./popup-options.ts";

export interface TooltipOptions extends OpenOptions {
  /** How long the pointer rests before the tip shows, ms. */
  delay?: number;
}

export interface TooltipContentOptions {
  side?: Side;
  align?: Align;
  offset?: number;
}

export const TOOLTIP_DELAY_MS = 600;

export const tooltipPrimitive = definePrimitive({
  name: "tooltip",
  options: { open: "boolean", defaultOpen: "boolean", onOpenChange: "callback", delay: "number" },
  state: (options: TooltipOptions) => ({
    ...openState(options),
    delay: options.delay ?? TOOLTIP_DELAY_MS,
  }),
  sync: (options) => ({ ...openSync(options), delay: options.delay ?? TOOLTIP_DELAY_MS }),
  api: (context) => openApi(context),
}).parts(
  {
    root: () => ({ element: "none" }),
    trigger: (state, api) => {
      const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
      const clear = (): void => {
        if (timer.current !== null) clearTimeout(timer.current);
        timer.current = null;
      };
      useEffect(
        () => () => {
          if (timer.current !== null) clearTimeout(timer.current);
        },
        [],
      );
      return {
        props: {
          onLayout: (bounds: Parameters<typeof api.setAnchor>[0]) => api.setAnchor(bounds),
          onHoverChange: (hovered: boolean) => {
            clear();
            if (!hovered) {
              api.setOpen(false, { reason: "pointer-leave" });
              return;
            }
            timer.current = setTimeout(
              () => api.setOpen(true, { reason: "pointer-rest" }),
              state.delay,
            );
          },
          onFocusChange: ({ focused, visible }: { focused: boolean; visible: boolean }) => {
            clear();
            api.setOpen(focused && visible, { reason: "focus" });
          },
          onPress: () => {
            clear();
            api.setOpen(false, { reason: "press" });
          },
        },
        data: { state: openName(state.open) },
      };
    },
    content: (state, _api, options: TooltipContentOptions) => {
      const host = useLayerHost();
      const presence = usePresence(state.open);
      const position = usePosition({
        anchor: state.anchor,
        side: options.side ?? "top",
        align: options.align ?? "center",
        offset: options.offset,
      });
      if (!presence.isMounted) return { element: "hidden" };
      return {
        props: { ...position.props, accessibilityRole: "tooltip", style: position.style },
        data: { state: presence.state, side: position.side, align: position.align },
        wrap: (element) => portalInto(host, element),
      };
    },
  },
  { content: ["side", "align", "offset"] },
);

export const Tooltip = createParts(tooltipPrimitive);
