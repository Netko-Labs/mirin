/**
 * Presence: whether something that opens and closes is mounted, and the
 * state it shows (kernel rule 3). Metal draws no transitions yet, so closing
 * unmounts at once. When it can animate, a closed part will stay mounted as
 * `data-state="closed"` until its exit ends, and the parts' API won't change.
 */

export interface Presence {
  /** Render it at all. */
  isMounted: boolean;
  /** What its `data-state` says. */
  state: "open" | "closed";
}

export function usePresence(open: boolean): Presence {
  return { isMounted: open, state: open ? "open" : "closed" };
}
