/** What an app's updater does between its checks and the restart, without the clock or the network. */
import type { UpdateStatus } from "../updater.ts";
import type { UpdateCandidate } from "../updates.ts";
import { isNewer } from "./update-release.ts";

interface UpdateFlowParts {
  /** The newest release, if this copy is older. */
  find(): Promise<UpdateCandidate | null>;
  /** Drop the version the last update replaced, once this one works. */
  settle(): Promise<unknown>;
  quit(): boolean | Promise<boolean>;
  /** Start this version again: the app has closed, but the new one couldn't take its place. */
  reopen(): void;
  onError(error: unknown, during: "check" | "install"): void;
}

export class UpdateFlow {
  #status: UpdateStatus = { kind: "current", checkedAt: null };
  #ready: UpdateCandidate | undefined;
  #looking: Promise<void> | undefined;
  readonly #listeners = new Set<() => void>();

  constructor(private readonly parts: UpdateFlowParts) {}

  readonly status = (): UpdateStatus => this.#status;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  check(takesFailed: boolean): Promise<void> {
    if (this.#status.kind === "installing") return Promise.resolve();
    this.#looking ??= this.#look(takesFailed).finally(() => {
      this.#looking = undefined;
    });
    return this.#looking;
  }

  async install(): Promise<void> {
    const candidate = this.#ready;
    if (!candidate?.installAndRestart || this.#status.kind === "installing") return;
    const { release } = candidate;
    let hasQuit = false;
    this.#set({ kind: "installing", release });
    try {
      await candidate.installAndRestart(async () => {
        hasQuit = (await this.parts.quit()) === true;
        return hasQuit;
      });
      // A newer one may have finished meanwhile, and the next restart takes that one.
      this.#set({ kind: "ready", release: this.#ready?.release ?? release });
    } catch (error) {
      this.#ready = undefined;
      this.#fail(error, "install");
      if (hasQuit) this.parts.reopen();
    }
  }

  async #look(takesFailed: boolean): Promise<void> {
    // A release that waits for its restart keeps its place while a newer one is looked for.
    const waiting = this.#ready;
    const show = (status: UpdateStatus): void => {
      if (!waiting) this.#set(status);
    };
    show({ kind: "checking" });
    try {
      // Settling clears the downloads too, so never under a release that waits.
      if (!waiting) await this.parts.settle();
      const found = await this.parts.find();
      if (!found || (waiting && !isNewer(found.release, waiting.release)))
        return show({ kind: "current", checkedAt: Date.now() });
      const { release } = found;
      if (found.hasFailed && !takesFailed) return show({ kind: "undone", release });
      if (!found.installAndRestart) throw new Error("This copy cannot install the release");
      await this.#download(found, show);
      this.#ready = found;
      // The person may have restarted into the waiting one meanwhile.
      if (this.status().kind !== "installing") this.#set({ kind: "ready", release });
    } catch (error) {
      if (waiting) this.parts.onError(error, "check");
      else this.#fail(error, "check");
    }
  }

  async #download(
    { release, stage }: UpdateCandidate,
    show: (status: UpdateStatus) => void,
  ): Promise<void> {
    let shown = 0;
    show({ kind: "downloading", release, share: 0 });
    await stage(({ received, total }) => {
      const share = total === 0 ? 1 : received / total;
      if (share - shown < 0.01) return;
      shown = share;
      show({ kind: "downloading", release, share });
    });
  }

  #fail(error: unknown, during: "check" | "install"): void {
    this.parts.onError(error, during);
    this.#set({ kind: "failed", during });
  }

  #set(status: UpdateStatus): void {
    this.#status = status;
    for (const listener of [...this.#listeners]) listener();
  }
}
