/**
 * Where a popup goes against its anchor: on a side (below by default), at
 * an alignment, flipped to the other side when it would run off the window,
 * then clamped inside it (Dashi's `placeMenu`, UI SDK's `position`). The
 * popup's own size is known only after Metal lays it out, so it is drawn
 * invisible until `onLayout` says it (kernel rule 2), unless its size is
 * given up front.
 */

import type { Bounds } from "@mirinjs/metal";
import { useState } from "react";
import { useLayerHost } from "./layer-host.tsx";

export type Side = "top" | "right" | "bottom" | "left";
export type Align = "start" | "center" | "end";

export interface Size {
  width: number;
  height: number;
}

export interface PlaceInput {
  anchor: Bounds;
  size: Size;
  /** The window; 0 when not known yet (nothing to keep inside). */
  room: Size;
  side?: Side;
  align?: Align;
  /** Gap between anchor and popup. */
  offset?: number;
  /** Margin kept from the window's edges. */
  margin?: number;
  flip?: boolean;
}

export interface Placement {
  x: number;
  y: number;
  side: Side;
  align: Align;
}

const OPPOSITE: Record<Side, Side> = { top: "bottom", bottom: "top", left: "right", right: "left" };

function along(start: number, length: number, size: number, align: Align): number {
  if (align === "start") return start;
  if (align === "end") return start + length - size;
  return start + (length - size) / 2;
}

function fits(
  side: Side,
  anchor: Bounds,
  size: Size,
  room: Size,
  offset: number,
  margin: number,
): boolean {
  if (room.width <= 0 || room.height <= 0) return true;
  if (side === "bottom")
    return anchor.y + anchor.height + offset + size.height <= room.height - margin;
  if (side === "top") return anchor.y - offset - size.height >= margin;
  if (side === "right") return anchor.x + anchor.width + offset + size.width <= room.width - margin;
  return anchor.x - offset - size.width >= margin;
}

const clamp = (value: number, low: number, high: number): number =>
  high < low ? low : Math.min(Math.max(value, low), high);

/** Pure placement, tested on its own. */
export function place({
  anchor,
  size,
  room,
  side = "bottom",
  align = "start",
  offset = 4,
  margin = 6,
  flip = true,
}: PlaceInput): Placement {
  const chosen =
    flip &&
    !fits(side, anchor, size, room, offset, margin) &&
    fits(OPPOSITE[side], anchor, size, room, offset, margin)
      ? OPPOSITE[side]
      : side;
  let x: number;
  let y: number;
  if (chosen === "bottom" || chosen === "top") {
    x = along(anchor.x, anchor.width, size.width, align);
    y = chosen === "bottom" ? anchor.y + anchor.height + offset : anchor.y - offset - size.height;
  } else {
    y = along(anchor.y, anchor.height, size.height, align);
    x = chosen === "right" ? anchor.x + anchor.width + offset : anchor.x - offset - size.width;
  }
  if (room.width > 0) x = clamp(x, margin, room.width - margin - size.width);
  if (room.height > 0) y = clamp(y, margin, room.height - margin - size.height);
  return { x: Math.round(x), y: Math.round(y), side: chosen, align };
}

export interface PositionOptions extends Omit<PlaceInput, "anchor" | "size" | "room"> {
  anchor: Bounds | null;
  /** The popup's size when known before layout (a menu's rows), so it never draws hidden. */
  size?: Size;
}

export interface Position extends Placement {
  /** The popup's size has been measured (or was given). */
  measured: boolean;
  props: { onLayout: (bounds: Bounds) => void };
  style: { position: "absolute"; left: number; top: number; opacity?: number };
}

export function usePosition({ anchor, size: known, ...rest }: PositionOptions): Position {
  const { size: room } = useLayerHost();
  const [measured, setMeasured] = useState<Size | null>(null);
  const size = known ?? measured;
  const placement = anchor
    ? place({ anchor, size: size ?? { width: 0, height: 0 }, room, ...rest })
    : { x: 0, y: 0, side: rest.side ?? "bottom", align: rest.align ?? "start" };
  const isShown = anchor !== null && size !== null;
  return {
    ...placement,
    measured: size !== null,
    props: {
      onLayout: (bounds) =>
        setMeasured((previous) =>
          previous && previous.width === bounds.width && previous.height === bounds.height
            ? previous
            : { width: bounds.width, height: bounds.height },
        ),
    },
    style: {
      position: "absolute",
      left: placement.x,
      top: placement.y,
      ...(isShown ? {} : { opacity: 0 }),
    },
  };
}
