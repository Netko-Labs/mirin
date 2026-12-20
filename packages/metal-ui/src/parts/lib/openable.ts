/**
 * What every popup primitive shares: an `open` value the app may own, the
 * trigger's bounds to place against, and the trigger's handle, where the
 * keyboard goes back when the popup closes.
 */

import type { Bounds } from "@mirinjs/metal";
import type { FocusTarget } from "../../behaviors/layer.tsx";
import type { ChangeDetails } from "../../kernel/controllable.ts";
import type { PartResult, PrimitiveContext } from "../../kernel/primitive.ts";

export interface OpenOptions {
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean, details: ChangeDetails) => void;
}

export interface OpenState {
  open: boolean;
  anchor: Bounds | null;
}

export const OPEN_OPTIONS = {
  open: "boolean",
  defaultOpen: "boolean",
  onOpenChange: "callback",
} as const;

export const openState = (options: OpenOptions): OpenState => ({
  open: options.open ?? options.defaultOpen ?? false,
  anchor: null,
});

export const openSync = (options: OpenOptions): Partial<OpenState> =>
  options.open === undefined ? {} : { open: options.open };

const sameBounds = (a: Bounds | null, b: Bounds): boolean =>
  a !== null && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;

export interface OpenApi {
  /** The trigger's handle; a layer gives the keyboard back to it. */
  trigger: { current: FocusTarget | null };
  setOpen(open: boolean, details: ChangeDetails): void;
  toggle(details: ChangeDetails): void;
  setAnchor(bounds: Bounds): void;
}

export function openApi<O, S extends OpenState>(context: PrimitiveContext<O, S>): OpenApi {
  const trigger: OpenApi["trigger"] = { current: null };
  return {
    trigger,
    setOpen: (open, details) => context.change("open", open as S["open"], details),
    toggle: (details) => context.change("open", !context.state().open as S["open"], details),
    setAnchor: (bounds) => {
      if (!sameBounds(context.state().anchor, bounds))
        context.set({ anchor: bounds } as Partial<S>);
    },
  };
}

export const openName = (open: boolean): string => (open ? "open" : "closed");

/** A trigger that opens on press (Space and Enter too), anchoring the popup to itself. */
export function pressTrigger(
  state: OpenState,
  api: OpenApi,
  role: "button" | "combobox" = "button",
): PartResult {
  return {
    props: {
      focusable: true,
      accessibilityRole: role,
      accessibilityState: { expanded: state.open },
      ref: (handle: unknown) => {
        api.trigger.current = (handle as FocusTarget | null) ?? null;
      },
      onLayout: (bounds: Bounds) => api.setAnchor(bounds),
      onPress: (event: { bounds?: Bounds }) => {
        if (event.bounds) api.setAnchor(event.bounds);
        api.toggle({ reason: "press", event });
      },
    },
    data: { state: openName(state.open) },
    control: {},
  };
}
