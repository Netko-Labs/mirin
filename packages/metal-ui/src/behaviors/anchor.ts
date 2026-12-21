/**
 * What a popup is placed against and where the keyboard goes back to: a
 * view's bounds (from its layout, or from the press that opened the popup)
 * and its handle. Spread `props` on the view.
 */

import type { Bounds } from "@mirinjs/metal";
import { useRef, useState } from "react";
import type { FocusTarget } from "./layer.tsx";

export interface Anchor {
  bounds: Bounds | null;
  /** The view's handle, for `useLayer({ returnFocusTo: anchor.handle })`. */
  handle: { current: FocusTarget | null };
  /** Take bounds from a press (`event.bounds`) or a point. */
  set(bounds: Bounds): void;
  props: {
    onLayout: (bounds: Bounds) => void;
    ref: (handle: unknown) => void;
  };
}

const same = (a: Bounds | null, b: Bounds): boolean =>
  a !== null && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;

export function useAnchor(): Anchor {
  const [bounds, setBounds] = useState<Bounds | null>(null);
  const handle = useRef<FocusTarget | null>(null);
  const set = (next: Bounds): void =>
    setBounds((previous) => (same(previous, next) ? previous : next));
  return {
    bounds,
    handle,
    set,
    props: {
      onLayout: set,
      ref: (value) => {
        handle.current = (value as FocusTarget | null) ?? null;
      },
    },
  };
}
