import { expect, test } from "bun:test";
import { createStore } from "@mirinjs/metal/store";

test("a store merges shallowly, keeps old snapshots and skips identical writes", () => {
  const item = { label: "one" };
  const queue = createStore({ item, count: 0, ratio: Number.NaN });
  const initial = queue.getState();
  const seen: number[] = [];
  queue.subscribe(() => seen.push(queue.getState().count));
  queue.setState({ count: 0, ratio: Number.NaN });
  queue.setState((state) => state);
  expect(queue.getState()).toBe(initial);
  queue.setState(({ count }) => ({ count: count + 1 }));
  expect(seen).toEqual([1]);
  expect(initial.count).toBe(0);
  expect(queue.getState().item).toBe(item);
});

test("keyed subscriptions only wake matching IDs for the field that changed", () => {
  const state = createStore({ selected: "a" as string | null, hovered: "a" });
  const seen: string[] = [];
  const off = state.subscribeKey("selected", "a", () => seen.push("a"));
  state.subscribeKey("selected", "b", () => seen.push("b"));
  state.subscribeKey("selected", "c", () => seen.push("c"));
  state.subscribeKey("hovered", "a", () => seen.push("hover"));
  state.setState({ selected: "b" });
  expect(seen).toEqual(["a", "b"]);
  off();
  off();
  state.setState({ selected: null });
  state.setState({ selected: "a" });
  state.setState({ hovered: "c" });
  expect(seen).toEqual(["a", "b", "b", "hover"]);
});

test("a nested batch reads its writes and publishes only the final selection", () => {
  const queue = createStore({ selected: "a", count: 0 });
  const seen: string[] = [];
  queue.subscribe(() => seen.push(queue.getState().selected));
  queue.subscribeKey("selected", "b", () => seen.push("intermediate"));
  queue.batch(() => {
    queue.setState({ selected: "b" });
    queue.batch(() => {
      queue.setState({ selected: "c", count: 1 });
    });
    expect(queue.getState().selected).toBe("c");
    expect(seen).toEqual([]);
  });
  const before = queue.getState();
  queue.batch(() => {
    queue.setState({ count: 2 });
    queue.setState({ count: 1 });
  });
  expect(queue.getState()).toBe(before);
  expect(seen).toEqual(["c"]);
});

test("a throw from the writer restores that batch's snapshot and subsequent writes still publish", () => {
  const queue = createStore({ selected: "a" });
  const before = queue.getState();
  const seen: string[] = [];
  queue.subscribe(() => seen.push(queue.getState().selected));
  expect(() =>
    queue.batch(() => {
      queue.setState({ selected: "b" });
      throw new Error("cancel");
    }),
  ).toThrow("cancel");
  expect(queue.getState()).toBe(before);
  queue.setState({ selected: "c" });
  expect(seen).toEqual(["c"]);
});

test("subscriptions added or removed during a pass and reentrant writes are isolated", () => {
  const state = createStore({ n: 0 });
  const seen: string[] = [];
  state.subscribe(() => {
    seen.push(`first ${state.getState().n}`);
    if (state.getState().n === 1) {
      off();
      state.subscribe(() => seen.push("late"));
      state.setState({ n: 2 });
    }
  });
  const off = state.subscribe(() => seen.push("removed"));
  state.setState({ n: 1 });
  expect(seen).toEqual(["first 1", "first 2", "late"]);
});

test("a throwing observer does not starve React or roll back an observed write", () => {
  const queue = createStore({ selected: "a" });
  const seen: string[] = [];
  const off = queue.subscribe(() => {
    throw new Error("failed observer");
  });
  queue.subscribeKey("selected", "b", () => seen.push(queue.getState().selected));
  expect(() =>
    queue.batch(() => {
      queue.setState({ selected: "b" });
    }),
  ).toThrow(AggregateError);
  off();
  queue.setState({ selected: "c" });
  expect(seen).toEqual(["b", "c"]);
});

test("a caught inner failure rolls back only the inner writes and preserves the outer commit", () => {
  const queue = createStore({ selected: "a", alerts: false });
  const seen: string[] = [];
  queue.subscribeKey("selected", "b", () => seen.push("first"));
  const off = queue.subscribeKey("selected", "b", () => seen.push("second"));
  queue.subscribeKey("selected", "c", () => seen.push("aborted"));
  queue.batch(() => {
    queue.setState({ selected: "b" });
    const before = queue.getState();
    expect(() =>
      queue.batch(() => {
        queue.setState({ selected: "c" });
        throw new Error("abort");
      }),
    ).toThrow("abort");
    expect(queue.getState()).toBe(before);
    queue.setState({ alerts: true });
    expect(seen).toEqual([]);
  });
  expect(queue.getState()).toEqual({ selected: "b", alerts: true });
  expect(seen).toEqual(["first", "second"]);
  off();
  queue.setState({ selected: "a" });
  expect(seen).toEqual(["first", "second", "first"]);
});

test("public store supports symbols, numeric keys and Map equality for IDs", () => {
  const selected = Symbol("selected");
  const store = createStore({ [selected]: 0, visible: true });
  let all = 0;
  const ids: number[] = [];
  store.subscribe(() => all++);
  store.subscribeKey(selected, -0, () => ids.push(0));
  store.subscribeKey(selected, Number.NaN, () => ids.push(Number.NaN));
  store.setState({ [selected]: -0 });
  expect(all).toBe(1);
  expect(ids).toEqual([]);
  store.batch(() => store.setState({ [selected]: Number.NaN }));
  store.setState({ [selected]: Number.NaN });
  expect(all).toBe(2);
  expect(ids).toEqual([0, Number.NaN]);
  store.setState({ [selected]: 2 });
  expect(ids).toEqual([0, Number.NaN, Number.NaN]);
  const patch = Object.defineProperty({}, "visible", { value: false, enumerable: false });
  store.setState(patch);
  expect(store.getState().visible).toBe(true);
  expect(all).toBe(3);
});

test("an accidental non-void batch cannot commit synchronous changes", () => {
  const store = createStore({ n: 1 });
  const before = store.getState();
  // Simulate a JavaScript caller without the TypeScript return-type guard.
  const bad = (() => {
    store.setState({ n: 2 });
    return Promise.resolve();
  }) as unknown as () => undefined;
  expect(() => store.batch(bad)).toThrow(TypeError);
  expect(store.getState()).toBe(before);
});
