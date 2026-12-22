/** Per-window application state. Only callers that share this instance share updates. */
type Id = string | number;
type Listener = () => void;
type Subscription = { notify: Listener; active: boolean };
type Listeners = Set<Subscription>;

export interface Store<S extends object> {
  /** A stable, read-only snapshot until a field changes. */
  getState(): Readonly<S>;
  /** Shallow merge. Nested values must be replaced immutably. */
  setState(change: Partial<S> | ((current: Readonly<S>) => Partial<S>)): undefined;
  subscribe(listener: Listener): () => void;
  /** Observe whether a field equals this application ID. IDs use Map equality. */
  subscribeKey<K extends keyof S>(field: K, id: S[K] & Id, listener: Listener): () => void;
  /** Synchronous writes are visible immediately. Publish once at the outermost return. */
  batch(write: () => undefined): void;
}

function isId(value: unknown): value is Id {
  return typeof value === "string" || typeof value === "number";
}

function listen(set: Listeners, notify: Listener, empty?: () => void): () => void {
  const entry = { notify, active: true };
  set.add(entry);
  return () => {
    if (!entry.active) return;
    entry.active = false;
    set.delete(entry);
    if (!set.size) empty?.();
  };
}

/** State and patches are immutable plain records with own enumerable keys. */
function changes<S extends object>(state: S, patch: Partial<S>): boolean {
  for (const field of Reflect.ownKeys(patch) as Array<keyof S>) {
    if (!Object.prototype.propertyIsEnumerable.call(patch, field)) continue;
    if (!Object.hasOwn(state, field) || !Object.is(state[field], patch[field])) return true;
  }
  return false;
}

/** Create a local store from an immutable plain record. Reading and writing never requires React. */
export function createStore<S extends object>(initial: S): Store<S> {
  let state = initial;
  let published = initial;
  let depth = 0;
  let publishing = false;
  const listeners: Listeners = new Set();
  const keyed = new Map<keyof S, Map<Id, Listeners>>();

  function publish(): void {
    if (depth || publishing) return;
    publishing = true;
    const errors: unknown[] = [];
    try {
      // A listener can write again. Finish the current pass, then deliver the latest snapshot.
      while (published !== state) {
        const previous = published;
        published = state;
        const pending = [...listeners];
        for (const [field, keys] of keyed) {
          const from = previous[field];
          const to = published[field];
          if (from === to || Object.is(from, to)) continue;
          if (isId(from)) for (const entry of keys.get(from) ?? []) pending.push(entry);
          if (isId(to)) for (const entry of keys.get(to) ?? []) pending.push(entry);
        }
        for (const entry of pending) {
          if (!entry.active) continue;
          try {
            entry.notify();
          } catch (error) {
            errors.push(error);
          }
        }
      }
    } finally {
      publishing = false;
    }
    if (errors.length) throw new AggregateError(errors, "Store notification failed");
  }

  return {
    getState: () => state,
    setState(change): undefined {
      const patch = typeof change === "function" ? change(state) : change;
      if (patch === state || !changes(state, patch)) return;
      state = { ...state, ...patch };
      publish();
    },
    subscribe: (listener) => listen(listeners, listener),
    subscribeKey(field, id, listener) {
      let keys = keyed.get(field);
      if (!keys) {
        keys = new Map();
        keyed.set(field, keys);
      }
      let set = keys.get(id);
      if (!set) {
        set = new Set();
        keys.set(id, set);
      }
      return listen(set, listener, () => {
        keys.delete(id);
        if (!keys.size) keyed.delete(field);
      });
    },
    batch(write) {
      const before = state;
      depth++;
      try {
        if (write() !== undefined) {
          throw new TypeError("Store batches must be synchronous and return nothing");
        }
        // Updates merge keys, so the final snapshot can only have added keys.
        if (before !== state && !changes(before, state)) state = before;
      } catch (error) {
        state = before;
        throw error;
      } finally {
        depth--;
      }
      publish();
    },
  };
}
