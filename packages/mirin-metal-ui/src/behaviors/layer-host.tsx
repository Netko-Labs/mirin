/** @jsxImportSource react */
/**
 * The window's top layer: one full-window view drawn after the app, which
 * popups, menus, dialogs and tooltips portal into, so a parent's clipping
 * never cuts them and they place against the whole window. It reports the
 * window's size. Mount one `LayerHost` around the app; without one, a layer
 * renders where it is declared.
 *
 * Layers opened later sit above earlier ones (they come later in the tree),
 * and Escape closes only the topmost (`useLayer`).
 */

import { type Bounds, createPortal, View } from "@mirinjs/metal";
import {
  createContext,
  type ReactElement,
  type ReactNode,
  useContext,
  useMemo,
  useRef,
  useState,
} from "react";

export interface LayerStack {
  /** Add a layer on top; the returned function removes it. */
  push(id: number): () => void;
  /** Whether `id` is the topmost open layer. */
  isTop(id: number): boolean;
}

export interface LayerHostValue {
  /** The portal target (a Metal host instance), or null before it mounts. */
  layer: unknown;
  /** The window's size in px (0 until the first layout). */
  size: { width: number; height: number };
  stack: LayerStack;
}

function createStack(): LayerStack {
  const open: number[] = [];
  return {
    push(id) {
      open.push(id);
      return () => {
        const at = open.lastIndexOf(id);
        if (at >= 0) open.splice(at, 1);
      };
    },
    isTop: (id) => open.at(-1) === id,
  };
}

const fallbackStack = createStack();
const LayerHostContext = createContext<LayerHostValue>({
  layer: null,
  size: { width: 0, height: 0 },
  stack: fallbackStack,
});

export function useLayerHost(): LayerHostValue {
  return useContext(LayerHostContext);
}

const FILL = { position: "absolute", top: 0, left: 0, right: 0, bottom: 0 } as const;

export function LayerHost({
  children,
  onResize,
}: {
  children?: ReactNode;
  onResize?: (bounds: Bounds) => void;
}): ReactElement {
  const [layer, setLayer] = useState<unknown>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const stack = useRef(createStack()).current;
  const value = useMemo(() => ({ layer, size, stack }), [layer, size, stack]);
  return (
    <LayerHostContext.Provider value={value}>
      <View style={{ flex: 1, flexDirection: "column", position: "relative" }}>
        {children}
        <View
          ref={setLayer}
          testID="window-layer"
          onLayout={(bounds) => {
            setSize({ width: bounds.width, height: bounds.height });
            onResize?.(bounds);
          }}
          style={FILL}
        />
      </View>
    </LayerHostContext.Provider>
  );
}

/** Render into the window layer when there is one, else in place. */
export function portalInto(host: LayerHostValue, node: ReactNode): ReactNode {
  if (!host.layer) return node;
  return createPortal(<View style={FILL}>{node}</View>, host.layer);
}
