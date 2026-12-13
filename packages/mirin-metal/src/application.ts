import { type NativeHostOptions, spawnNativeHost } from "./host.ts";
import { validateAppId } from "./lib/app-directories.ts";

type Host = ReturnType<typeof spawnNativeHost>;

export interface ApplicationOptions {
  binaryPath: string;
  /** Compositor identity shared by the application's windows. */
  appId?: string;
}

/** Regular windows can veto a close. Layer surfaces and deferred hosts cannot. */
export interface ApplicationWindowOptions
  extends Omit<NativeHostOptions, "appId" | "askToClose" | "deferred" | "surface"> {
  /** Return a decision. Calling close or quit from here would wait on that same decision. */
  beforeClose?: (reason: "close" | "quit") => boolean | Promise<boolean>;
}

export interface Application {
  open(name: string, options?: ApplicationWindowOptions): Host;
  get(name: string): Host | undefined;
  /** A snapshot in opening order. A window stays registered until its host exits. */
  list(): string[];
  /** Resolves after exit, or to false for a missing window or refused close. */
  close(name: string): Promise<boolean>;
  /** Ask every window before closing any of them. A successful quit is final. */
  quit(): Promise<boolean>;
}

interface Entry {
  host: Host;
  beforeClose?: ApplicationWindowOptions["beforeClose"];
  exited: Promise<void>;
  closing?: Promise<boolean>;
  dismiss?: () => void;
  alive: boolean;
  edits: number;
}

/** Own the lifetime of named windows in one Bun process. Each gets its own native host. */
export function createApplication({ binaryPath, appId }: ApplicationOptions): Application {
  if (appId !== undefined) validateAppId(appId);
  const windows = new Map<string, Entry>();
  let quitting: Promise<boolean> | undefined;

  async function approve(entry: Entry, reason: "close" | "quit"): Promise<boolean> {
    if (!entry.alive || !entry.beforeClose) return true;
    // A crash while a prompt is open must not leave quit waiting for an answer
    // from a window that no longer exists.
    // Keep just one waiter. Racing against the same long-lived exit promise
    // on every cancelled close would retain all previous attempts.
    const answer = Promise.withResolvers<boolean>();
    entry.dismiss = () => answer.resolve(true);
    try {
      void Promise.resolve(entry.beforeClose(reason)).then(answer.resolve, answer.reject);
      return (await answer.promise) === true;
    } finally {
      entry.dismiss = undefined;
    }
  }

  async function stop(entry: Entry): Promise<void> {
    if (entry.alive) entry.host.close();
    await entry.exited;
  }

  function close(name: string): Promise<boolean> {
    const entry = windows.get(name);
    if (!entry) return Promise.resolve(false);
    if (entry.closing) return entry.closing;
    if (quitting) return quitting;
    const edits = entry.edits;
    // Publish the pending decision before invoking any application callback.
    entry.closing = Promise.resolve().then(async () => {
      try {
        if (!(await approve(entry, "close")) || (entry.alive && entry.edits !== edits))
          return false;
        await stop(entry);
        return true;
      } finally {
        entry.closing = undefined;
      }
    });
    return entry.closing;
  }

  function open(name: string, options: ApplicationWindowOptions = {}): Host {
    if (quitting) throw new Error("Cannot open a window while quitting");
    if (typeof name !== "string" || !name.trim()) throw new Error("Expected a window name");
    if (windows.has(name)) throw new Error("Window name already in use");
    const { beforeClose, ...native } = options;
    if (
      "surface" in native ||
      "deferred" in native ||
      (native.env?.MIRIN_METAL_SURFACE ?? process.env.MIRIN_METAL_SURFACE) !== undefined
    ) {
      throw new Error("An application manages regular windows only");
    }
    const host = spawnNativeHost(binaryPath, {
      ...native,
      appId,
      askToClose: true,
      env: {
        ...native.env,
        ...(appId ? { MIRIN_METAL_APP_ID: appId } : {}),
        MIRIN_METAL_CLOSE: "ask",
        MIRIN_METAL_DEFERRED: "0",
      },
    });
    const { promise: exited, resolve } = Promise.withResolvers<void>();
    const entry: Entry = { host, beforeClose, exited, alive: true, edits: 0 };
    windows.set(name, entry);
    host.onExit(() => {
      entry.alive = false;
      entry.dismiss?.();
      windows.delete(name);
      resolve();
    });
    host.onEvent((event) => {
      if (event.type === "change") entry.edits++;
      if (event.type !== "close-request" || !entry.alive) return;
      void close(name).catch((error: unknown) => {
        console.error("[mirin-metal] window close failed", error);
      });
    });
    return host;
  }

  function quit(): Promise<boolean> {
    if (quitting) return quitting;
    const entries = [...windows.values()];
    // An earlier individual close has its own consent. Wait for its outcome
    // before asking the remaining windows about the app-wide quit.
    const pending = entries.flatMap((entry) => entry.closing ?? []);
    quitting = Promise.all(pending).then(async (decisions) => {
      if (decisions.includes(false)) return false;
      // A previously approved document may change while a different window
      // is awaiting a decision. Ask again on the next quit instead of losing it.
      const approved = new Map<Entry, number>();
      for (const entry of entries) {
        approved.set(entry, entry.edits);
        if (!(await approve(entry, "quit"))) return false;
      }
      if (entries.some((entry) => entry.alive && approved.get(entry) !== entry.edits)) return false;
      await Promise.all(entries.map(stop));
      return true;
    });
    const resume = (): void => {
      quitting = undefined;
    };
    void quitting.then((accepted) => {
      if (!accepted) resume();
    }, resume);
    return quitting;
  }

  return {
    open,
    close,
    quit,
    get: (name) => windows.get(name)?.host,
    list: () => [...windows.keys()],
  };
}
