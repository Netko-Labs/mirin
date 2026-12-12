/**
 * A menu opened from a button. Its content is a layer with roving focus:
 * arrows, Home and End move between items, typing jumps to an item, Escape
 * and a press outside close it, choosing an item closes it, and the keyboard
 * goes back to the trigger.
 *
 *   <Menu.Root>
 *     <Menu.Trigger><Text>File</Text></Menu.Trigger>
 *     <Menu.Content>
 *       <Menu.Item value="open" onSelect={open}><Text>Open…</Text></Menu.Item>
 *       <Menu.Separator />
 *       <Menu.Item value="close" disabled><Text>Close</Text></Menu.Item>
 *     </Menu.Content>
 *   </Menu.Root>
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
import { OPEN_OPTIONS, openState, openSync, pressTrigger } from "./lib/openable.ts";
import type { MenuContentOptions, MenuItemOptions, OpenOptions } from "./popup-options.ts";

export const menuPrimitive = definePrimitive({
  name: "menu",
  options: OPEN_OPTIONS,
  state: (options: OpenOptions) => openState(options),
  sync: openSync,
  api: (context) => menuApi(context),
}).parts(
  {
    root: () => ({ element: "none" }),
    trigger: (state, api) => pressTrigger(state, api),
    content: (state, api, options: MenuContentOptions) => menuContent(state, api, options),
    item: (state, api, options: MenuItemOptions) => menuItem(state, api, options),
    separator: () => menuSeparator(),
    label: () => menuLabel(),
  },
  { content: MENU_CONTENT_OPTIONS, item: MENU_ITEM_OPTIONS },
);

export const Menu = createParts(menuPrimitive);
