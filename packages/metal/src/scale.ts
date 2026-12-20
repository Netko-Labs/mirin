/**
 * The window's scale factor, device pixels per point, as its host says it
 * (a `scale` event with the window's first frame and on each change): 1 on
 * a plain screen, 2 on a sharp one, 1.75 between. A view that must draw a
 * line one device pixel wide at any scale (a hairline baked into a picture)
 * reads it with `useWindowScale()`.
 */

import {
  createContext,
  createElement,
  type ReactNode,
  useContext,
  useSyncExternalStore,
} from "react";
import type { NativeEvent } from "./types.ts";

/** Holds the scale the host last said for one mounted root: null until it says (a host from before never does). */
export class ScaleStore {
  #scale: number | null = null;
  readonly #listeners = new Set<() => void>();

  readonly get = (): number | null => this.#scale;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** Hear one of the host's events: a `scale` report. */
  hear(event: NativeEvent): void {
    if (event.type !== "scale" || event.scale === this.#scale) return;
    this.#scale = event.scale;
    for (const listener of this.#listeners) listener();
  }
}

const ScaleContext = createContext<ScaleStore | null>(null);
const unsaid = (): number | null => null;
const noopSubscribe = (): (() => void) => () => {};

/** Wrap `children` so `useWindowScale()` reads `store`. */
export function withScale(store: ScaleStore, children: ReactNode): ReactNode {
  return createElement(ScaleContext.Provider, { value: store }, children);
}

/**
 * The window's scale factor (device pixels per point), following it as the
 * window moves between screens. Null outside a rendered root and until the
 * host says: a view picks its own default then.
 */
export function useWindowScale(): number | null {
  const store = useContext(ScaleContext);
  return useSyncExternalStore(store?.subscribe ?? noopSubscribe, store?.get ?? unsaid);
}
