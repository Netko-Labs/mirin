/**
 * Selection over keyed items (a listbox, a table's rows, a sidebar): a
 * press selects one; with multiple selection, ⇧ extends a range from the
 * anchor and ❖ (or ⌃) toggles one (UI SDK's `createSelection`, the Mac's
 * modifiers). Items are known by key, so a press on an item that is gone
 * does nothing (kernel rule 1). Pure; `useSelection` keeps it.
 */

import type { Modifiers } from "@mirinjs/metal";
import { useRef } from "react";
import { type ChangeDetails, useControllable } from "../kernel/controllable.ts";

export type SelectionMode = "single" | "multiple";

export interface SelectionState {
  selected: readonly string[];
  /** Where a ⇧-range starts: the last item pressed without ⇧. */
  anchor: string | null;
}

const NONE: Modifiers = { shift: false, control: false, alt: false, super: false };

/** The selection after a press on `key`. */
export function pressSelect(
  state: SelectionState,
  key: string,
  order: readonly string[],
  mode: SelectionMode,
  modifiers: Modifiers = NONE,
): SelectionState {
  if (!order.includes(key)) return state;
  if (mode === "single") return { selected: [key], anchor: key };
  if (modifiers.shift && state.anchor !== null && order.includes(state.anchor)) {
    const from = order.indexOf(state.anchor);
    const to = order.indexOf(key);
    const range = order.slice(Math.min(from, to), Math.max(from, to) + 1);
    return { selected: range, anchor: state.anchor };
  }
  if (modifiers.super || modifiers.control) {
    const isSelected = state.selected.includes(key);
    return {
      selected: isSelected
        ? state.selected.filter((each) => each !== key)
        : [...state.selected, key],
      anchor: key,
    };
  }
  return { selected: [key], anchor: key };
}

export interface SelectionOptions {
  mode?: SelectionMode;
  value?: readonly string[];
  defaultValue?: readonly string[];
  onValueChange?: (value: readonly string[], details: ChangeDetails) => void;
}

export interface Selection {
  selected: readonly string[];
  isSelected(key: string): boolean;
  /** A press on `key` with the modifiers held, among the items in `order`. */
  press(key: string, order: readonly string[], modifiers?: Modifiers): void;
  set(keys: readonly string[]): void;
}

const EMPTY: readonly string[] = [];

export function useSelection({
  mode = "single",
  value,
  defaultValue = EMPTY,
  onValueChange,
}: SelectionOptions = {}): Selection {
  const [selected, setSelected] = useControllable<readonly string[]>({
    value,
    defaultValue,
    onChange: onValueChange,
  });
  const anchor = useRef<string | null>(selected.at(-1) ?? null);
  return {
    selected,
    isSelected: (key) => selected.includes(key),
    press(key, order, modifiers) {
      const next = pressSelect({ selected, anchor: anchor.current }, key, order, mode, modifiers);
      anchor.current = next.anchor;
      setSelected(next.selected, { reason: "press" });
    },
    set: (keys) => setSelected(keys, { reason: "api" }),
  };
}
