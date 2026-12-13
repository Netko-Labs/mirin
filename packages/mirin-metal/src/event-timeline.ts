import type { Bounds, NativeEvent, NativeRoot } from "./types.ts";

const kinds = [
  "press",
  "runpress",
  "hover",
  "pointer",
  "contextmenu",
  "focus",
  "key",
  "keydown",
  "windowkey",
  "change",
  "submit",
  "selection",
  "accessaction",
  "wheel",
  "scroll",
  "drop",
  "dragend",
] as const satisfies readonly NativeEvent["type"][];
type Interaction = (typeof kinds)[number];
const interactions = new Set<NativeEvent["type"]>(kinds);

function isInteraction(type: NativeEvent["type"]): type is Interaction {
  return interactions.has(type);
}

export interface TimelineEntry {
  /** Increasing interaction number for this timeline. */
  sequence: number;
  type: Interaction;
  nodeId: string;
  /** Wall clock in milliseconds when Bun received the event. */
  receivedAt: number;
  /** Painted geometry at dispatch, in logical window pixels. */
  bounds: Bounds | null;
  /** First observed host frame after receipt. Several inputs can share a frame. */
  frame: { at: number; latencyMs: number; renderMs: number; frameMs: number } | null;
}

interface Observer {
  event(event: NativeEvent, bounds?: Bounds): void;
  trace(line: string): void;
}

// Internal hook shared with the stdio transport. Never retain raw lines,
// event payloads, test IDs, or references to the application tree.
export const observeTimeline = Symbol("observeTimeline");
const FRAME =
  /^\[mirin-metal trace\] (\d{1,16}\.\d) render \d+x\d+ took (\d+\.\d+)ms, frame (\d+\.\d+)ms,/;

/** Bounded developer diagnostics, enabled by passing a timeline to spawnNativeHost. */
export class NativeEventTimeline {
  readonly #capacity: number;
  readonly #records: { owner: symbol; entry: TimelineEntry }[] = [];
  #sequence = 0;

  constructor(capacity = 128) {
    if (!Number.isInteger(capacity) || capacity < 1 || capacity > 4096) {
      throw new RangeError("Timeline capacity must be an integer between 1 and 4096");
    }
    this.#capacity = capacity;
  }

  /** Chronological snapshots, optionally restricted to a native node. */
  entries(nodeId?: string): TimelineEntry[] {
    return this.#records
      .filter(({ entry }) => nodeId === undefined || entry.nodeId === nodeId)
      .map(({ entry }) => structuredClone(entry));
  }

  /** Look up a currently mounted test ID without recording its name. */
  inspect(root: Pick<NativeRoot, "nodeId">, testID: string): TimelineEntry[] {
    const id = root.nodeId(testID);
    return id === undefined ? [] : this.entries(id);
  }

  clear(): void {
    this.#records.length = 0;
  }

  /** @internal Installed by the host transport once per process. */
  [observeTimeline](): Observer {
    // A second host can share a timeline, but never complete another
    // host's pending interactions.
    const owner = Symbol();
    let waiting = false;
    return {
      event: ({ type, nodeId }, bounds) => {
        if (!isInteraction(type) || !/^(?:root|\d{1,16})$/.test(nodeId)) return;
        if (this.#records.length === this.#capacity) this.#records.shift();
        this.#records.push({
          owner,
          entry: {
            sequence: ++this.#sequence,
            type,
            nodeId,
            receivedAt: Date.now(),
            bounds: bounds ?? null,
            frame: null,
          },
        });
        waiting = true;
      },
      trace: (line) => {
        if (!waiting) return;
        const match = FRAME.exec(line);
        if (!match) return;
        const at = Number(match[1]);
        const renderMs = Number(match[2]);
        const frameMs = Number(match[3]);
        if (![at, renderMs, frameMs].every(Number.isFinite)) return;
        waiting = false;
        for (const record of this.#records) {
          const { entry } = record;
          if (record.owner !== owner || entry.frame) continue;
          if (at < entry.receivedAt) {
            // stderr and stdout can arrive in either order.
            waiting = true;
            continue;
          }
          entry.frame = { at, latencyMs: at - entry.receivedAt, renderMs, frameMs };
        }
      },
    };
  }
}
