/**
 * A value an app may own (controlled: it passes `value` and listens) or
 * leave to the component (uncontrolled: `defaultValue`). Every part keeps
 * its values this way and never a second copy (kernel rule 4).
 */

import { useCallback, useRef, useState } from "react";

/** Why a value changed, passed to the app's `on…Change` (UI SDK's change details). */
export interface ChangeDetails {
  /** What did it: "press", "keyboard", "dismiss", "typeahead", … */
  reason: string;
  /** The event behind it, when there was one. */
  event?: unknown;
}

export interface ControllableOptions<T> {
  /** The app's value; when given (not `undefined`) the app owns it. */
  value?: T;
  defaultValue: T;
  onChange?: (value: T, details: ChangeDetails) => void;
}

export type SetControllable<T> = (next: T | ((previous: T) => T), details?: ChangeDetails) => void;

const NO_DETAILS: ChangeDetails = { reason: "api" };

export function useControllable<T>({
  value,
  defaultValue,
  onChange,
}: ControllableOptions<T>): [T, SetControllable<T>] {
  const [own, setOwn] = useState<T>(defaultValue);
  const isControlled = value !== undefined;
  const current = isControlled ? value : own;
  const latest = useRef(current);
  latest.current = current;
  const listener = useRef(onChange);
  listener.current = onChange;

  const set = useCallback<SetControllable<T>>(
    (next, details = NO_DETAILS) => {
      const resolved =
        typeof next === "function" ? (next as (previous: T) => T)(latest.current) : next;
      if (Object.is(resolved, latest.current)) return;
      if (!isControlled) {
        // Two sets before a render (a hover in and out read from one chunk of
        // the host's events): the second compares against the first. A
        // controlled value is the app's to keep, so it waits for the render.
        latest.current = resolved;
        setOwn(resolved);
      }
      listener.current?.(resolved, details);
    },
    [isControlled],
  );
  return [current, set];
}
