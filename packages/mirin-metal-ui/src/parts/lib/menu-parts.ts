/**
 * The parts a menu and a context menu share: the content (a layer, placed,
 * with roving focus and typeahead over its items), items, separators and
 * labels. Items register by `value` (kernel rule 1: events find items by
 * key), in the order they mount.
 */

import { createContext, createElement, useContext, useEffect } from "react";
import { useLayer } from "../../behaviors/layer.tsx";
import { type Align, type Side, usePosition } from "../../behaviors/position.ts";
import { usePresence } from "../../behaviors/presence.ts";
import { type Roving, type RovingItem, useRoving } from "../../behaviors/roving.ts";
import type { ChangeDetails } from "../../kernel/controllable.ts";
import type { PartResult, PrimitiveContext } from "../../kernel/primitive.ts";
import { type OpenApi, type OpenState, openApi } from "./openable.ts";

export interface MenuApi extends OpenApi {
  register(value: string, item: Omit<RovingItem, "key">): () => void;
  items(): readonly RovingItem[];
}

/**
 * The content's roving focus, for its items. A context, not a field on the
 * api: items are the app's elements, which React doesn't render again when
 * only the content does, and a highlight must reach them.
 */
const RovingContext = createContext<Roving | null>(null);

export function menuApi<O, S extends OpenState>(context: PrimitiveContext<O, S>): MenuApi {
  const registry = new Map<string, Omit<RovingItem, "key">>();
  let ordered: RovingItem[] = [];
  const refresh = (): void => {
    ordered = [...registry].map(([key, item]) => ({ key, ...item }));
  };
  return {
    ...openApi(context),
    register(value, item) {
      registry.set(value, item);
      refresh();
      return () => {
        if (registry.get(value) === item) registry.delete(value);
        refresh();
      };
    },
    items: () => ordered,
  };
}

export interface MenuContentOptions {
  side?: Side;
  align?: Align;
  offset?: number;
  /** Where the keyboard starts: the first item (default), an item's value, or none. */
  initialFocus?: "first" | "none" | string;
}

export const MENU_CONTENT_OPTIONS = ["side", "align", "offset", "initialFocus"] as const;

export function menuContent(
  state: OpenState,
  api: MenuApi,
  options: MenuContentOptions,
): PartResult {
  const presence = usePresence(state.open);
  const layer = useLayer({
    open: state.open,
    onDismiss: (reason) => api.setOpen(false, { reason }),
    returnFocusTo: api.trigger,
  });
  const position = usePosition({
    anchor: state.anchor,
    side: options.side,
    align: options.align,
    offset: options.offset,
  });
  const initial = options.initialFocus ?? "first";
  const roving = useRoving({
    items: api.items,
    active: state.open,
    initialFocus: initial === "none" ? null : initial,
  });
  if (!presence.isMounted) return { element: "hidden" };
  return {
    props: {
      ...layer.props,
      ...position.props,
      ...roving.groupProps,
      accessibilityRole: "menu",
      style: position.style,
      onWindowKeyDown: (event: Parameters<Roving["onKey"]>[0]) => {
        if (!roving.onKey(event)) layer.props.onWindowKeyDown(event);
      },
    },
    data: { state: presence.state, side: position.side, align: position.align },
    wrap: (element) =>
      layer.portal(createElement(RovingContext.Provider, { value: roving }, element)),
  };
}

export interface MenuItemOptions {
  value: string;
  /** What typeahead matches; the value when not given. */
  textValue?: string;
  disabled?: boolean;
  /** Chosen: by press, Space or Enter. The menu closes after. */
  onSelect?: (details: ChangeDetails) => void;
}

export const MENU_ITEM_OPTIONS = ["value", "textValue", "disabled", "onSelect"] as const;

export function menuItem(
  _state: OpenState,
  api: MenuApi,
  options: MenuItemOptions,
): PartResult<{ highlighted: boolean }> {
  const { value, textValue, disabled = false, onSelect } = options;
  useEffect(
    () => api.register(value, { label: textValue ?? value, disabled }),
    [api, value, textValue, disabled],
  );
  const roving = useContext(RovingContext);
  const highlighted = roving?.highlighted === value;
  return {
    props: {
      ...(roving?.itemProps(value) ?? {}),
      focusable: !disabled,
      accessibilityRole: "menuitem",
      accessibilityState: { disabled },
      onPress: disabled
        ? null
        : (event: unknown) => {
            onSelect?.({ reason: "select", event });
            api.setOpen(false, { reason: "select", event });
          },
    },
    data: { highlighted, disabled },
    state: { highlighted },
    control: { disabled },
  };
}

export const menuSeparator = (): PartResult => ({
  props: { accessibilityRole: "separator" },
});

export const menuLabel = (): PartResult => ({});

export { openApi };
