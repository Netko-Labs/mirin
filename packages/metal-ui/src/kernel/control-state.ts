/**
 * The states a control draws: pressed, hovered, focused (and whether the
 * keyboard put focus there, so a ring shows), disabled. Metal has no pressed
 * state of its own for a style function, so it is learned from `onPointer`:
 * down presses, up (anywhere: Metal keeps the pointer until the button
 * lifts) lets go. Focus comes from the host's focus events (`onFocusChange`).
 * From Dashi's `control-state.tsx`.
 *
 * A look the host can draw itself (`hoverBackgroundColor`, and the pressed
 * and hover styles of newer hosts) changes in the same frame; one drawn from
 * these flags waits for a round trip through Bun.
 */

import type { PointerInfo } from "@mirinjs/metal";
import { useMemo, useRef, useState } from "react";

export interface ControlFlags {
  pressed: boolean;
  hovered: boolean;
  focused: boolean;
  /** Focused, and the keyboard put it there: the ring shows (`:focus-visible`). */
  focusVisible: boolean;
}

export interface FocusChange {
  focused: boolean;
  visible: boolean;
}

export interface ControlState {
  flags: ControlFlags;
  /** Spread on the view the control draws. */
  props: {
    onPointer: (event: PointerInfo) => void;
    onHoverChange: (hovered: boolean) => void;
    onFocusChange: (event: FocusChange) => void;
  };
}

const IDLE: ControlFlags = { pressed: false, hovered: false, focused: false, focusVisible: false };

/** A held button: a move keeps it held, only `up` lets go. */
export function isHeld(phase: PointerInfo["phase"], wasHeld: boolean): boolean {
  if (phase === "down") return true;
  if (phase === "up") return false;
  return wasHeld;
}

export function useControlState({ disabled = false }: { disabled?: boolean } = {}): ControlState {
  const [flags, setFlags] = useState<ControlFlags>(IDLE);
  // Events read from one chunk of the host's output arrive before a render:
  // each compares against the last one, not against what was rendered.
  const latest = useRef(flags);
  const isDisabled = useRef(disabled);
  isDisabled.current = disabled;

  const props = useMemo<ControlState["props"]>(() => {
    const update = (patch: Partial<ControlFlags>): void => {
      const next = { ...latest.current, ...patch };
      if (
        next.pressed === latest.current.pressed &&
        next.hovered === latest.current.hovered &&
        next.focused === latest.current.focused &&
        next.focusVisible === latest.current.focusVisible
      )
        return;
      latest.current = next;
      setFlags(next);
    };
    return {
      onPointer: (event) =>
        update({ pressed: !isDisabled.current && isHeld(event.phase, latest.current.pressed) }),
      onHoverChange: (hovered) => update({ hovered }),
      onFocusChange: ({ focused, visible }) =>
        update({ focused, focusVisible: focused && visible }),
    };
  }, []);

  const shown = disabled ? { ...flags, pressed: false } : flags;
  return { flags: shown, props };
}
