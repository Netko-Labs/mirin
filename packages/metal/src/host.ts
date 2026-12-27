/**
 * Stdio transport for `mirin-metal-host` (crates/mirin-metal/src/bin/host.rs).
 * Each line carries one tree, patch or command on stdin or one event on stdout.
 */

import { observeTimeline } from "./event-timeline.ts";
import type { NativeHostOptions } from "./host-options.ts";
import { desktopChannel } from "./lib/desktop-channel.ts";
import { markAnnounces } from "./lib/handshake.ts";
import { nativeEventFromRecord, parseBounds } from "./lib/native-events.ts";
import { markWrites } from "./lib/outlet.ts";
import { markRequestedClose } from "./lib/requested-close.ts";
import { parseToplevelEvent, toplevelCommand } from "./lib/toplevels.ts";
import { tell } from "./lib/transport-listeners.ts";
import { exclusiveZoneLine } from "./lib/wire.ts";
import type { DesktopHostTransport, HostExit, NativeEvent, ToplevelEvent } from "./types.ts";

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
): DesktopHostTransport {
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
  if (options.font !== undefined) env.MIRIN_METAL_FONT = options.font;
  if (options.displayFont !== undefined) env.MIRIN_METAL_DISPLAY_FONT = options.displayFont;
  if (options.monoFont !== undefined) env.MIRIN_METAL_MONO_FONT = options.monoFont;
  Object.assign(env, options.env);
  const timeline = options.timeline?.[observeTimeline]();
  if (timeline) env.MIRIN_METAL_TRACE = "1";
  const child = Bun.spawn([binaryPath], {
    stdin: "pipe",
    stdout: "pipe",
    stderr: options.onStderr || timeline ? "pipe" : "inherit",
    env,
  });
  if (child.stderr instanceof ReadableStream) {
    const listener = options.onStderr;
    void forwardLines(child.stderr, (line) => {
      timeline?.trace(line);
      if (listener) tell([listener], line);
      else if (!line.startsWith("[mirin-metal trace]")) console.error(line);
    });
  }
  const desktop = desktopChannel((line) => {
    child.stdin.write(`${line}\n`);
    return child.stdin.flush();
  });
  const listeners: Array<(event: NativeEvent) => void> = [];
  // The host's word on patches, kept: it is said once, as the host starts,
  // and a host kept warm said it long before anything rendered into it.
  let protocol: NativeEvent | null = null;
  const toplevelListeners: Array<(event: ToplevelEvent) => void> = [];
  const closeListeners: Array<() => void> = [];
  const exitListeners: Array<(exit: HostExit) => void> = [];
  let exit: HostExit | null = null;
  void child.exited.then(() => {
    desktop.close();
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
    if (!record || desktop.receive(record)) return;
    const toplevel = parseToplevelEvent(record);
    if (toplevel) {
      tell(toplevelListeners, toplevel);
      return;
    }
    const event = nativeEventFromRecord(record);
    if (event) {
      timeline?.event(event, parseBounds(record.bounds));
      if (event.type === "protocol") {
        protocol = event;
        desktop.announce(event.desktop, event);
      }
      tell(listeners, event);
    }
  }).then(desktop.close, desktop.close);

  // The host's first line says which patch protocol it takes (or a host
  // from before patches says nothing): the first tree waits for it.
  const transport = markAnnounces<DesktopHostTransport>({
    desktop: desktop.services,
    // The renderer keeps its independent first-tree fallback for old hosts.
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
      desktop.command(JSON.stringify({ sim: command }));
    },
    onToplevel(listener) {
      toplevelListeners.push(listener);
    },
    toplevel(id, action) {
      desktop.command(toplevelCommand(id, action));
    },
    unlock() {
      desktop.command('{"unlock":true}');
    },
    setTitle(title) {
      desktop.command(JSON.stringify({ title }));
    },
    setSize(width, height) {
      const size = {
        width: Math.max(1, Math.round(width)),
        height: Math.max(1, Math.round(height)),
      };
      desktop.command(JSON.stringify({ size }));
    },
    setMinSize(width, height) {
      const minSize = {
        width: Math.max(1, Math.round(width)),
        height: Math.max(1, Math.round(height)),
      };
      desktop.command(JSON.stringify({ minSize }));
    },
    setExclusiveZone(zone) {
      desktop.command(exclusiveZoneLine(zone));
    },
    open(window) {
      desktop.command(JSON.stringify({ open: window }));
    },
    hide() {
      desktop.command('{"hide":true}');
    },
    setReduceMotion(reduce) {
      desktop.command(JSON.stringify({ reduceMotion: reduce === true }));
    },
    setCaretBlink(on) {
      desktop.command(JSON.stringify({ caretBlink: on === true }));
    },
    close() {
      if (!exit) markRequestedClose(transport);
      desktop.close();
      void child.stdin.end();
      child.kill();
    },
  });
  // The pipe takes what it has room for and the sink copies the rest: the bytes are the driver's again.
  markWrites(transport, (line) => {
    child.stdin.write(line);
    void child.stdin.flush();
  });
  return transport;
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
