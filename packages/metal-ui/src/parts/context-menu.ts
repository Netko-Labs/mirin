/**
 * A menu opened by a right-click on an area, at the pointer: the same
 * content, items, separators and labels as `Menu`. The menu opens to the
 * right of and below the point, flipped where the window ends (Dashi's
 * `placeMenu`).
 *
 *   <ContextMenu.Root>
 *     <ContextMenu.Trigger>{rows}</ContextMenu.Trigger>
 *     <ContextMenu.Content>…</ContextMenu.Content>
 *   </ContextMenu.Root>
 */

import { createParts, definePrimitive } from "../kernel/index.ts";
import {
  MENU_CONTENT_OPTIONS,
  MENU_ITEM_OPTIONS,
  menuApi,
  menuContent,
  menuItem,
  menuLabel,
  menuSeparator,
} from "./lib/menu-parts.ts";
import { OPEN_OPTIONS, openName, openState, openSync } from "./lib/openable.ts";
import type { MenuContentOptions, MenuItemOptions, OpenOptions } from "./popup-options.ts";

export const contextMenuPrimitive = definePrimitive({
  name: "context-menu",
  options: OPEN_OPTIONS,
  state: (options: OpenOptions) => openState(options),
  sync: openSync,
  api: (context) => menuApi(context),
}).parts(
  {
    root: () => ({ element: "none" }),
    trigger: (state, api) => ({
      props: {
        onContextMenu: (event: { x: number; y: number }) => {
          api.setAnchor({ x: event.x, y: event.y, width: 0, height: 0 });
          api.setOpen(true, { reason: "context-menu", event });
        },
      },
      data: { state: openName(state.open) },
    }),
    content: (state, api, options: MenuContentOptions) =>
      menuContent(state, api, { side: "bottom", align: "start", offset: 0, ...options }),
    item: (state, api, options: MenuItemOptions) => menuItem(state, api, options),
    separator: () => menuSeparator(),
    label: () => menuLabel(),
  },
  { content: MENU_CONTENT_OPTIONS, item: MENU_ITEM_OPTIONS },
);

export const ContextMenu = createParts(contextMenuPrimitive);
