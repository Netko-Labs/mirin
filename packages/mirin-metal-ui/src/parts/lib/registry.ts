/**
 * Items that register by key as they mount (a menu's, a listbox's, a
 * select's options), in mount order, so a container knows their labels for
 * typeahead and their order for ranges and arrows without reading its
 * children. Events find items by key (kernel rule 1).
 */

import { useEffect } from "react";
import type { RovingItem } from "../../behaviors/roving.ts";

export interface Registry {
  register(key: string, item: Omit<RovingItem, "key">): () => void;
  items(): readonly RovingItem[];
  keys(): readonly string[];
  label(key: string | null): string | undefined;
}

export function createRegistry(onChange?: () => void): Registry {
  const entries = new Map<string, Omit<RovingItem, "key">>();
  let ordered: RovingItem[] = [];
  const refresh = (): void => {
    ordered = [...entries].map(([key, item]) => ({ key, ...item }));
    onChange?.();
  };
  return {
    register(key, item) {
      entries.set(key, item);
      refresh();
      return () => {
        if (entries.get(key) === item) entries.delete(key);
        refresh();
      };
    },
    items: () => ordered,
    keys: () => ordered.map((item) => item.key),
    label: (key) => (key === null ? undefined : entries.get(key)?.label),
  };
}

/** Register an item while it is mounted. */
export function useRegistered(
  registry: Registry,
  key: string,
  label: string,
  disabled: boolean,
): void {
  useEffect(() => registry.register(key, { label, disabled }), [registry, key, label, disabled]);
}
