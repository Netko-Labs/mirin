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
 */

import { createContext, createElement, type ReactNode, useContext, useEffect } from "react";
import type { NativeEvent } from "./types.ts";

/** Who wants the window's controls hidden now, and what its host last heard of it. */
export class WindowControls {
  #hiders = 0;
  /** The host takes the `windowControls` line. */
  #takes = false;
  /** What the host last heard: shown, its default. */
  #shown = true;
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

  /** Hear one of the host's events: its `protocol` line says whether it takes the line. */
  hear(event: NativeEvent): void {
    if (event.type !== "protocol") return;
    this.#takes = event.windowControls === true;
    // A host that has just said its word shows them: it hears the app's anew.
    this.#shown = true;
    this.#tell();
  }

  #tell(): void {
    const shown = this.#hiders === 0;
    if (!this.#takes || shown === this.#shown) return;
    this.#shown = shown;
    this.#send(JSON.stringify({ windowControls: shown }));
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
