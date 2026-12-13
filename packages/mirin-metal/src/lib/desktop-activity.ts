import type { DesktopServices } from "../desktop.ts";
import { type DesktopRequest, invalid } from "./desktop-wire.ts";
import { tell } from "./transport-listeners.ts";

type ActivityServices = Pick<
  DesktopServices,
  "idleSeconds" | "watchIdle" | "preventIdleSleep" | "withIdleSleepPrevented"
>;

interface Watch {
  seconds: number;
  last: boolean | null;
  listener: (idle: boolean | null) => void;
}

export function activityServices(request: DesktopRequest): {
  services: ActivityServices;
  close(): void;
} {
  const watches = new Set<Watch>();
  let closed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let sampling = false;
  let manual = false;
  let jobs = 0;
  let guard: Promise<void> | undefined;

  function idleSeconds(): Promise<number> {
    return request(
      { op: "idleSeconds" },
      (n): n is number =>
        typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= 0xffff_ffff,
    );
  }

  function schedule(): void {
    if (!sampling && !timer && watches.size) timer = setTimeout(sample, 1000);
  }

  async function sample(): Promise<void> {
    timer = undefined;
    sampling = true;
    const seconds = await idleSeconds().catch(() => null);
    for (const watch of [...watches]) {
      const next = seconds === null ? null : seconds >= watch.seconds;
      if (next === watch.last || !watches.has(watch)) continue;
      watch.last = next;
      tell([watch.listener], next);
    }
    sampling = false;
    schedule();
  }

  function set(enabled: boolean): Promise<void> {
    return request({ op: "preventIdleSleep", enabled }, (value) => value === null).then(() => {});
  }

  // The host serializes transitions. All overlapping jobs await the same
  // successful acquisition before running any application code.
  function acquire(): Promise<void> {
    if (!guard) {
      const pending = set(true);
      guard = pending;
      void pending.catch(() => {
        if (guard === pending) guard = undefined;
      });
    }
    return guard;
  }

  function release(): Promise<void> {
    guard = undefined;
    return set(false);
  }

  return {
    services: {
      idleSeconds,
      async watchIdle(seconds, listener) {
        if (
          !Number.isInteger(seconds) ||
          seconds < 1 ||
          seconds > 0xffff_ffff ||
          typeof listener !== "function"
        )
          return invalid();
        const last = (await idleSeconds()) >= seconds;
        const watch = { seconds, last, listener };
        if (!closed) {
          watches.add(watch);
          tell([listener], last);
          schedule();
        }
        return () => {
          watches.delete(watch);
          if (!watches.size) {
            clearTimeout(timer);
            timer = undefined;
          }
        };
      },
      async preventIdleSleep(enabled) {
        if (typeof enabled !== "boolean") return invalid();
        manual = enabled;
        if (enabled) {
          try {
            await acquire();
          } catch (error) {
            if (!guard) manual = false;
            throw error;
          }
        } else if (!jobs) await release();
      },
      async withIdleSleepPrevented(job) {
        if (typeof job !== "function") return invalid();
        jobs++;
        try {
          await acquire();
          return await job();
        } finally {
          jobs--;
          if (!manual && !jobs && guard) await release();
        }
      },
    },
    close() {
      closed = true;
      watches.clear();
      clearTimeout(timer);
      guard = undefined;
    },
  };
}
