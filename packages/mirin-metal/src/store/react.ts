/** The React adapter only reads snapshots. The normal reconciler owns native mutations. */
import { useCallback, useMemo, useSyncExternalStore } from "react";
import type { Store } from "./state.ts";

/** Read a selected value. Equal results retain the last snapshot for this selector. */
export function useStore<S extends object, T>(
  store: Store<S>,
  select: (state: Readonly<S>) => T,
  equal: (previous: T, next: T) => boolean = Object.is,
): T {
  // Cache within a single selector, including repeated reads during a concurrent render.
  const read = useMemo(() => {
    let last: Readonly<S> | undefined;
    let value: T;
    return () => {
      const state = store.getState();
      if (state !== last) {
        const next = select(state);
        if (last === undefined || !equal(value, next)) value = next;
        last = state;
      }
      return value;
    };
  }, [store, select, equal]);
  return useSyncExternalStore(store.subscribe, read, read);
}

/** A single-selection list. A change wakes the rows leaving and entering the selection. */
export function useSelected<S extends object, K extends keyof S>(
  store: Store<S>,
  field: K,
  id: S[K] & (string | number),
): boolean {
  const subscribe = useCallback(
    (notify: () => void) => store.subscribeKey(field, id, notify),
    [store, field, id],
  );
  const read = (): boolean => {
    const value = store.getState()[field];
    return value === id || Object.is(value, id);
  };
  return useSyncExternalStore(subscribe, read, read);
}
