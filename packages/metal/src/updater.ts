/** The update flow an app needs: check, download, wait for the person, restart. */
import { dirname } from "node:path";
import { useSyncExternalStore } from "react";
import { isCompiled } from "./lib/update-bundle.ts";
import { UpdateFlow } from "./lib/update-flow.ts";
import { packagedVersion } from "./packaged.ts";
import { checkForUpdate, removePreviousVersion, type UpdateOptions } from "./updates.ts";

export type UpdateStatus =
  /** A development run, or a build without a version. It never checks. */
  | { kind: "unsupported" }
  | { kind: "current"; checkedAt: number | null }
  | { kind: "checking" }
  /** `share` is how much of it arrived, from 0 to 1. */
  | { kind: "downloading"; release: number | string; share: number }
  /** Downloaded and verified. `restart` installs it. */
  | { kind: "ready"; release: number | string }
  | { kind: "installing"; release: number | string }
  /** This release crashed after its restart, and the app went back. `retry` takes it again. */
  | { kind: "undone"; release: number | string }
  | { kind: "failed"; during: "check" | "install" };

export interface UpdaterOptions extends Omit<UpdateOptions, "currentRelease"> {
  /** Defaults to the version given to `mirin-metal build`. */
  currentRelease?: number | string;
  /** Close every window and owned resource before the restart, for example
   * `app.quit`. Return false to stay open. If it throws, the app is taken to
   * be open still. */
  quit(): boolean | Promise<boolean>;
  /** Whether this version works. The one it replaced is kept until it does.
   * Defaults to having run for 30 seconds. */
  isWorking?(): boolean;
  /** Milliseconds between automatic checks: 4 hours by default. Null checks
   * only when `check` is called. */
  checkEvery?: number | null;
  /** Defaults to stderr. */
  onError?(error: unknown, during: "check" | "install"): void;
}

export interface Updater {
  /** A stable snapshot until it changes. */
  status(): UpdateStatus;
  subscribe(listener: () => void): () => void;
  /** Check now, and download what is found. */
  check(): Promise<void>;
  /** Check, and take a release this device went back from. */
  retry(): Promise<void>;
  /** Install the downloaded release and start it in this one's place. */
  restart(): Promise<void>;
  /** End the automatic checks. */
  stop(): void;
}

const SETTLE_MS = 30_000;
const CHECK_EVERY_MS = 4 * 60 * 60_000;
const UNSUPPORTED: UpdateStatus = { kind: "unsupported" };

const inert: Updater = {
  status: () => UNSUPPORTED,
  subscribe: () => () => {},
  check: async () => {},
  retry: async () => {},
  restart: async () => {},
  stop: () => {},
};

/** A launch of its own, since taking over this process may be what failed. */
function reopen(): never {
  const app = process.execPath;
  const command =
    process.platform === "darwin" ? ["/usr/bin/open", "-n", dirname(dirname(dirname(app)))] : [app];
  Bun.spawn(command, { env: process.env, stdio: ["ignore", "ignore", "ignore"] }).unref();
  process.exit(1);
}

function report(error: unknown, during: "check" | "install"): void {
  console.error(`[mirin-metal] update ${during} failed:`, error);
}

/**
 * Keep a packaged app current. It checks 30 seconds after the start and then
 * every few hours, downloads quietly and waits for `restart`. Call
 * `rollBackFailedUpdate` in the entry file too, to go back from a release
 * that crashes.
 */
export function createUpdater(options: UpdaterOptions): Updater {
  const { quit, isWorking = () => true, checkEvery = CHECK_EVERY_MS, onError = report } = options;
  const { currentRelease = packagedVersion() } = options;
  if (!isCompiled(options.appId) || currentRelease === undefined) return inert;
  const settle = async (): Promise<unknown> => isWorking() && removePreviousVersion(options.appId);
  const flow = new UpdateFlow({
    find: () => checkForUpdate({ ...options, currentRelease }),
    settle,
    quit,
    reopen,
    onError,
  });
  let every: ReturnType<typeof setInterval> | undefined;
  const first = setTimeout(() => {
    if (checkEvery === null) {
      settle().catch((error: unknown) => onError(error, "check"));
      return;
    }
    void flow.check(false);
    every = setInterval(() => void flow.check(false), checkEvery);
    every.unref();
  }, SETTLE_MS);
  first.unref();
  return {
    status: flow.status,
    subscribe: flow.subscribe,
    check: () => flow.check(false),
    retry: () => flow.check(true),
    restart: () => flow.install(),
    stop() {
      clearTimeout(first);
      clearInterval(every);
    },
  };
}

/** The updater's status, kept current in a component. */
export function useUpdater(updater: Updater): UpdateStatus {
  return useSyncExternalStore(updater.subscribe, updater.status, updater.status);
}
