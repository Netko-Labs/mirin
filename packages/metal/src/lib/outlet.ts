/**
 * How a line written as bytes (`line.ts`) reaches a transport. One that can
 * take the bytes says so to the driver alone, and is given them, newline
 * and all; any other gets the string its `send` takes. A transport whose
 * `send` was replaced since (a wrapper that listens in) gets strings too.
 *
 * Internal: `spawnNativeHost` marks its transports; no public type says it.
 */

import type { NativeTransport } from "../types.ts";

const WRITES = Symbol("mirin-metal.writes-bytes");

interface Writes {
  send: NativeTransport["send"];
  write: (line: Uint8Array) => void;
}

/** Mark `transport` as one that writes a line's bytes; `write` keeps none of them. */
export function markWrites<T extends NativeTransport>(transport: T, write: Writes["write"]): T {
  Object.defineProperty(transport, WRITES, { value: { send: transport.send, write } });
  return transport;
}

const decoder = new TextDecoder();

/** Send a line, its newline included. */
export function sendLine(transport: NativeTransport, line: Uint8Array): void {
  const writes = (transport as { [WRITES]?: Writes })[WRITES];
  if (writes !== undefined && writes.send === transport.send) writes.write(line);
  else transport.send(decoder.decode(line.subarray(0, -1)));
}
