/**
 * Roving focus over a list of items (a menu, a listbox, tabs): one Tab
 * stop, the arrows, Home and End move between items (Metal's `focusGroup`
 * does that in the host), and the highlighted item follows the keyboard and
 * the pointer. Typeahead jumps to an item by its label. Items are known by
 * key, never by index, so an event for an item that is gone does nothing
 * (kernel rule 1). From UI SDK's `createRovingFocus` and Dashi's `litAfter`.
 *
 * Moving the keyboard to an item from the driver (typeahead, `focusOnMount`)
 * needs a host that says `focusCall`; on an older one only the highlight moves.
 */

import type { WindowKeyInfo } from "@mirinjs/metal";
import { useEffect, useRef, useState } from "react";
import type { FocusTarget } from "./layer.tsx";
import { type Buffer, isTypeaheadKey, match, type TypeaheadItem, typed } from "./typeahead.ts";

export interface RovingItem extends TypeaheadItem {}

export interface RovingOptions {
  /** The items in order, or a function that reads them now (items that register as they mount). */
  items: readonly RovingItem[] | (() => readonly RovingItem[]);
  /** The item highlighted when the app owns it. */
  highlighted?: string | null;
  onHighlightChange?: (key: string | null) => void;
  /** Press the item the arrows reach (a tab list, a sidebar). */
  selectsOnFocus?: boolean;
  /** Whether the items are shown (an open menu). Default true. */
  active?: boolean;
  /** Move the keyboard to an item each time it becomes active: the first enabled one, or a key. */
  initialFocus?: "first" | string | null;
  typeahead?: boolean;
}

export interface Roving {
  highlighted: string | null;
  /** Highlight an item and, by default, move the keyboard to it. */
  highlight(key: string | null, options?: { focus?: boolean; visible?: boolean }): void;
  groupProps: { focusGroup: true; selectsOnFocus?: true };
  itemProps(key: string): {
    focusable: boolean;
    ref: (handle: unknown) => void;
    onHoverChange: (hovered: boolean) => void;
    onFocusChange: (event: { focused: boolean }) => void;
  };
  /** Window keys for typeahead: compose into the container's `onWindowKeyDown`. */
  onKey(event: WindowKeyInfo): boolean;
}

export function useRoving({
  items,
  highlighted: controlled,
  onHighlightChange,
  selectsOnFocus = false,
  active = true,
  initialFocus = null,
  typeahead = true,
}: RovingOptions): Roving {
  const [own, setOwn] = useState<string | null>(null);
  const highlighted = controlled !== undefined ? controlled : own;
  const handles = useRef(new Map<string, FocusTarget>());
  const list = (): readonly RovingItem[] => (typeof items === "function" ? items() : items);
  const latest = useRef({ list, highlighted, onHighlightChange });
  latest.current = { list, highlighted, onHighlightChange };
  const buffer = useRef<Buffer>({ text: "", at: 0 });

  const has = (key: string | null): boolean =>
    key === null || latest.current.list().some((item) => item.key === key && !item.disabled);

  const highlight = (
    key: string | null,
    { focus = true, visible }: { focus?: boolean; visible?: boolean } = {},
  ): void => {
    if (!has(key)) return;
    if (key !== latest.current.highlighted) {
      latest.current.highlighted = key;
      if (controlled === undefined) setOwn(key);
      latest.current.onHighlightChange?.(key);
    }
    if (focus && key !== null)
      handles.current.get(key)?.focus?.(visible === undefined ? undefined : { visible });
  };

  // Each time it becomes active: the starting item, from the options it opened with.
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when `active` changes only
  useEffect(() => {
    if (!active) {
      highlight(null, { focus: false });
      return;
    }
    if (initialFocus === null) return;
    const first = latest.current.list().find((item) => !item.disabled)?.key ?? null;
    // The ring shows if the keyboard opened it (the host's own rule).
    highlight(initialFocus === "first" ? first : initialFocus);
  }, [active]);

  return {
    highlighted,
    highlight,
    groupProps: { focusGroup: true, ...(selectsOnFocus ? { selectsOnFocus: true as const } : {}) },
    itemProps: (key) => ({
      focusable: !list().find((item) => item.key === key)?.disabled,
      ref: (handle) => {
        if (handle) handles.current.set(key, handle as FocusTarget);
        else handles.current.delete(key);
      },
      // The pointer highlights without taking the keyboard; arrows then go on from here.
      onHoverChange: (hovered) => {
        if (hovered) highlight(key, { focus: false });
      },
      onFocusChange: ({ focused }) => {
        if (focused) highlight(key, { focus: false });
      },
    }),
    onKey: (event) => {
      if (!typeahead || !isTypeaheadKey(event)) return false;
      buffer.current = typed(buffer.current, event.text ?? event.key, Date.now());
      const next = match(latest.current.list(), buffer.current.text, latest.current.highlighted);
      if (next !== null) highlight(next, { visible: true });
      return next !== null;
    },
  };
}
