/**
 * Hiding the window's controls: the traffic lights a unified title bar shows
 * over the window (`useWindowChrome().controls`). An app whose sidebar holds
 * them in its top row hides them while the sidebar is hidden
 * (`useHideWindowControls(true)`), and they come back with it. The host is
 * told with a `{"windowControls": false}` line, only when its `protocol`
 * line says `windowControls` (an older host would refuse the line): on Dashi
 * the compositor hides them where it can (dashi-chrome-v1 version 4; an older
 * Dashi keeps showing them), on macOS the native title bar's go. Their area,
 * `controls`, is reported as before, so the app can lay out for their return.
 *
 * Placing them: an app whose sidebar can sit on the right, or float in,
 * puts the controls in that sidebar's first row
 * (`useWindowControlsOrigin({ x, y })`, the top-left of their area in window
 * pixels; `null` puts them back). The host hears a
 * `{"windowControlsOrigin": {"x": …, "y": …}}` line (or `null`), only when
 * its `protocol` line says `windowControlsOrigin`. Only Dashi places them
 * (dashi-chrome-v1 version 6), and then the `chrome` event says `movable`
 * (`useWindowChrome().movable`) and reports `controls` at the new place;
 * elsewhere (an older Dashi, macOS, other platforms) nothing moves, and an
 * app keeps its layout around them.
 */

import { createContext, createElement, type ReactNode, useContext, useEffect, useRef } from "react";
import type { NativeEvent } from "./types.ts";

/** Where the controls' area goes, window pixels from the top-left. */
export interface ControlsOrigin {
  x: number;
  y: number;
}

/** One mounted placer: where it wants the controls (null: no word). */
interface Placer {
  origin: ControlsOrigin | null;
}

/** A placer's handle: move it, or let go. */
export interface ControlsPlacement {
  move(origin: ControlsOrigin | null): void;
  release(): void;
}

const sameOrigin = (a: ControlsOrigin | null, b: ControlsOrigin | null): boolean =>
  a === null || b === null ? a === b : a.x === b.x && a.y === b.y;

/** Who wants the window's controls hidden now, and what its host last heard of it. */
export class WindowControls {
  #hiders = 0;
  /** The host takes the `windowControls` line. */
  #takes = false;
  /** What the host last heard: shown, its default. */
  #shown = true;
  /** Who places the controls, in the order they came: the last with a word wins. */
  readonly #placers: Placer[] = [];
  /** The host takes the `windowControlsOrigin` line. */
  #places = false;
  /** Where the host last heard they go: null, the platform's place (its default). */
  #origin: ControlsOrigin | null = null;
  readonly #send: (line: string) => void;

  constructor(send: (line: string) => void) {
    this.#send = send;
  }

  /** Hide the controls until the returned function is called (any one hider hides them). */
  hide(): () => void {
    this.#hiders += 1;
    this.#tell();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.#hiders -= 1;
      this.#tell();
    };
  }

  /** Place the controls until the returned placement is released (the last placer with a word wins). */
  place(): ControlsPlacement {
    const placer: Placer = { origin: null };
    this.#placers.push(placer);
    let released = false;
    return {
      move: (origin) => {
        if (released || sameOrigin(placer.origin, origin)) return;
        placer.origin = origin && { x: Math.round(origin.x), y: Math.round(origin.y) };
        this.#tellOrigin();
      },
      release: () => {
        if (released) return;
        released = true;
        this.#placers.splice(this.#placers.indexOf(placer), 1);
        this.#tellOrigin();
      },
    };
  }

  /** Hear one of the host's events: its `protocol` line says which lines it takes. */
  hear(event: NativeEvent): void {
    if (event.type !== "protocol") return;
    this.#takes = event.windowControls === true;
    this.#places = event.windowControlsOrigin === true;
    // A host that has just said its word shows them at their place: it hears the app's anew.
    this.#shown = true;
    this.#origin = null;
    this.#tell();
    this.#tellOrigin();
  }

  #tell(): void {
    const shown = this.#hiders === 0;
    if (!this.#takes || shown === this.#shown) return;
    this.#shown = shown;
    this.#send(JSON.stringify({ windowControls: shown }));
  }

  #tellOrigin(): void {
    const origin = this.#placers.findLast((placer) => placer.origin !== null)?.origin ?? null;
    if (!this.#places || sameOrigin(origin, this.#origin)) return;
    this.#origin = origin;
    this.#send(JSON.stringify({ windowControlsOrigin: origin }));
  }
}

const ControlsContext = createContext<WindowControls | null>(null);

/** Wrap `children` so `useHideWindowControls()` reaches `controls`. */
export function withWindowControls(controls: WindowControls, children: ReactNode): ReactNode {
  return createElement(ControlsContext.Provider, { value: controls }, children);
}

/**
 * While `hidden` (and the component is mounted), the window's controls are
 * hidden: none drawn, and a press where they were goes to the window's own
 * views. They show again once no mounted component hides them. Nothing
 * outside a rendered root, on a host or a compositor that can't, or on a
 * window without a unified title bar.
 */
export function useHideWindowControls(hidden: boolean): void {
  const controls = useContext(ControlsContext);
  useEffect(() => (controls && hidden ? controls.hide() : undefined), [controls, hidden]);
}

/**
 * While mounted, the window's controls go to `origin`: the top-left of their
 * area, in window pixels (`null`: where the platform puts them). The
 * compositor draws them and takes their presses there, and
 * `useWindowChrome().controls` then reports them there. Only where
 * `useWindowChrome().movable` is true (Dashi's dashi-chrome-v1 v6, on a host
 * that takes it); elsewhere they stay put. When several mounted components
 * place them, the one placed last wins; unmounted, its word goes.
 */
export function useWindowControlsOrigin(origin: ControlsOrigin | null): void {
  const controls = useContext(ControlsContext);
  const placement = useRef<ControlsPlacement | null>(null);
  // Where it wants them now, for a placement made later in this commit.
  const wanted = useRef(origin);
  wanted.current = origin;
  useEffect(() => {
    if (!controls) return undefined;
    const placed = controls.place();
    placed.move(wanted.current);
    placement.current = placed;
    return () => {
      placed.release();
      placement.current = null;
    };
  }, [controls]);
  const x = origin?.x;
  const y = origin?.y;
  useEffect(() => {
    placement.current?.move(x === undefined || y === undefined ? null : { x, y });
  }, [x, y]);
}
