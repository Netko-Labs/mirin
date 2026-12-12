/**
 * Stdio transport for `mirin-metal-host` (crates/mirin-metal/src/bin/host.rs).
 * Each line carries one tree, patch or command on stdin or one event on stdout.
 */

import type { NativeHostOptions } from "./host-options.ts";
import { markAnnounces } from "./lib/handshake.ts";
import { nativeEventFromRecord } from "./lib/native-events.ts";
import { parseToplevelEvent, toplevelCommand } from "./lib/toplevels.ts";
import { exclusiveZoneLine } from "./lib/wire.ts";
import type { HostExit, NativeEvent, NativeHostTransport, ToplevelEvent } from "./types.ts";

export type {
  LayerSurfaceOptions,
  LockSurfaceOptions,
  NativeHostOptions,
  SurfaceOptions,
} from "./host-options.ts";

/** One NDJSON line from the host as an object, or null. */
function parseRecord(line: string): Record<string, unknown> | null {
  let value: unknown;
  try {
    value = JSON.parse(line);
  } catch {
    return null;
  }
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Parse one NDJSON line from the host into a typed event, or null. */
export function parseNativeEvent(line: string): NativeEvent | null {
  const record = parseRecord(line);
  return record ? nativeEventFromRecord(record) : null;
}

export function spawnNativeHost(
  binaryPath: string,
  options: NativeHostOptions = {},
): NativeHostTransport {
  // Bun.spawn's default environment is the one the process started with;
  // pass the live `process.env` so runtime assignments reach the host.
  const env: Record<string, string> = {};
  for (const [key, value] of Object.entries(process.env)) {
    if (value !== undefined) env[key] = value;
  }
  if (options.deferred) env.MIRIN_METAL_DEFERRED = "1";
  if (options.title !== undefined && !options.deferred) env.MIRIN_METAL_TITLE = options.title;
  if (options.appId !== undefined) env.MIRIN_METAL_APP_ID = options.appId;
  if (options.appName !== undefined) env.MIRIN_METAL_APP_NAME = options.appName;
  if (options.capabilities !== undefined) {
    env.MIRIN_METAL_CAPABILITIES = options.capabilities.join(",");
  }
  if (options.width !== undefined && options.height !== undefined) {
    env.MIRIN_METAL_SIZE = `${Math.round(options.width)}x${Math.round(options.height)}`;
  }
  if (options.minWidth !== undefined && options.minHeight !== undefined) {
    env.MIRIN_METAL_MIN_SIZE = `${Math.max(1, Math.round(options.minWidth))}x${Math.max(1, Math.round(options.minHeight))}`;
  }
  if (options.surface !== undefined) env.MIRIN_METAL_SURFACE = JSON.stringify(options.surface);
  if (options.titleBar !== undefined) env.MIRIN_METAL_TITLEBAR = options.titleBar;
  if (options.reduceMotion === true) env.MIRIN_METAL_REDUCE_MOTION = "1";
  if (options.caretBlink === false) env.MIRIN_METAL_CARET_BLINK = "0";
  if (options.askToClose) env.MIRIN_METAL_CLOSE = "ask";
  if (options.textAntialiasing !== undefined) env.MIRIN_METAL_TEXT = options.textAntialiasing;
  if (options.fonts !== undefined && options.fonts.length > 0) {
    env.MIRIN_METAL_FONT_FILES = options.fonts.join(process.platform === "win32" ? ";" : ":");
  }
  if (options.displayFont !== undefined) env.MIRIN_METAL_DISPLAY_FONT = options.displayFont;
  Object.assign(env, options.env);
  const child = Bun.spawn([binaryPath], {
    stdin: "pipe",
    stdout: "pipe",
    stderr: options.onStderr ? "pipe" : "inherit",
    env,
  });
  if (options.onStderr && child.stderr instanceof ReadableStream) {
    void forwardLines(child.stderr, options.onStderr);
  }
  const listeners: Array<(event: NativeEvent) => void> = [];
  // The host's word on patches, kept: it is said once, as the host starts,
  // and a host kept warm said it long before anything rendered into it.
  let protocol: NativeEvent | null = null;
  const toplevelListeners: Array<(event: ToplevelEvent) => void> = [];
  const closeListeners: Array<() => void> = [];
  // A listener is the app's code, called from a reader nothing awaits: a throw
  // would be an unhandled rejection, which ends the driver and leaves the host
  // with a window nobody answers.
  const tell = <T>(all: Array<(value: T) => void>, value: T): void => {
    for (const listener of all) {
      try {
        listener(value);
      } catch (error) {
        console.error("[mirin-metal] a transport listener threw:", error);
      }
    }
  };
  const exitListeners: Array<(exit: HostExit) => void> = [];
  let exit: HostExit | null = null;
  void child.exited.then(() => {
    exit = {
      code: child.signalCode ? null : child.exitCode,
      // Typed as a number by some Bun versions' types; at run time it's a name ("SIGSEGV").
      signal: child.signalCode ? String(child.signalCode) : null,
    };
    tell(exitListeners, exit);
    tell(closeListeners, undefined);
  });

  void forwardLines(child.stdout, (line) => {
    const record = parseRecord(line);
    if (!record) return;
    const toplevel = parseToplevelEvent(record);
    if (toplevel) {
      tell(toplevelListeners, toplevel);
      return;
    }
    const event = nativeEventFromRecord(record);
    if (event) {
      if (event.type === "protocol") protocol = event;
      tell(listeners, event);
    }
  });

  // The host's first line says which patch protocol it takes (or a host
  // from before patches says nothing): the first tree waits for it.
  return markAnnounces<NativeHostTransport>({
    send(treeJson) {
      child.stdin.write(`${treeJson}\n`);
      void child.stdin.flush();
    },
    onEvent(listener) {
      listeners.push(listener);
      // A listener that comes after the host's word hears it now: `render`
      // would otherwise wait `HOST_WORD_MS` for it and never patch.
      if (protocol) listener(protocol);
    },
    onClose(listener) {
      closeListeners.push(listener);
    },
    onExit(listener) {
      if (exit) listener(exit);
      else exitListeners.push(listener);
    },
    simulate(command) {
      child.stdin.write(`${JSON.stringify({ sim: command })}\n`);
      void child.stdin.flush();
    },
    onToplevel(listener) {
      toplevelListeners.push(listener);
    },
    toplevel(id, action) {
      child.stdin.write(`${toplevelCommand(id, action)}\n`);
      void child.stdin.flush();
    },
    unlock() {
      child.stdin.write('{"unlock":true}\n');
      void child.stdin.flush();
    },
    setTitle(title) {
      child.stdin.write(`${JSON.stringify({ title })}\n`);
      void child.stdin.flush();
    },
    setSize(width, height) {
      const size = {
        width: Math.max(1, Math.round(width)),
        height: Math.max(1, Math.round(height)),
      };
      child.stdin.write(`${JSON.stringify({ size })}\n`);
      void child.stdin.flush();
    },
    setMinSize(width, height) {
      const minSize = {
        width: Math.max(1, Math.round(width)),
        height: Math.max(1, Math.round(height)),
      };
      child.stdin.write(`${JSON.stringify({ minSize })}\n`);
      void child.stdin.flush();
    },
    setExclusiveZone(zone) {
      child.stdin.write(`${exclusiveZoneLine(zone)}\n`);
      void child.stdin.flush();
    },
    open(window) {
      child.stdin.write(`${JSON.stringify({ open: window })}\n`);
      void child.stdin.flush();
    },
    hide() {
      child.stdin.write('{"hide":true}\n');
      void child.stdin.flush();
    },
    setReduceMotion(reduce) {
      child.stdin.write(`${JSON.stringify({ reduceMotion: reduce === true })}\n`);
      void child.stdin.flush();
    },
    setCaretBlink(on) {
      child.stdin.write(`${JSON.stringify({ caretBlink: on === true })}\n`);
      void child.stdin.flush();
    },
    close() {
      void child.stdin.end();
      child.kill();
    },
  });
}

/** Read a byte stream as text and hand each complete line to `onLine`. */
async function forwardLines(
  stream: ReadableStream<Uint8Array>,
  onLine: (line: string) => void,
): Promise<void> {
  const decoder = new TextDecoder();
  const reader = stream.getReader();
  let buffered = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buffered += decoder.decode(value, { stream: true });
    const lines = buffered.split("\n");
    buffered = lines.pop() ?? "";
    for (const line of lines) onLine(line);
  }
}
