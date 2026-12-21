import type { NativeHostTransport } from "../types.ts";

// host.close() can end a process with a signal. Keep that intent local to
// the driver so it is distinguishable from an unexpected signal on exit.
const requested = new WeakSet<NativeHostTransport>();

export function markRequestedClose(host: NativeHostTransport): void {
  requested.add(host);
}

export function requestedClose(host: NativeHostTransport): boolean {
  return requested.has(host);
}
