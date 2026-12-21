import { expect, test } from "bun:test";
import { createStore, useSelected, useStore } from "@mirinjs/metal/store";
import { useEffect, useState } from "react";
import { standIn } from "../bench/lib/standin.ts";
import { Queue, strategies } from "../bench/store/queue.tsx";
import { render, Text, View } from "../src/index.ts";

for (const strategy of strategies) {
  test(`${strategy} sends only the changed rows and skips a repeated selection`, async () => {
    const ready = Promise.withResolvers<void>();
    const host = standIn({ keep: true });
    const ids = ["1041", "1042", "1043", "1044"];
    let rows = 0;
    const root = render(
      <Queue strategy={strategy} ids={ids} onReady={ready.resolve} onRow={() => rows++} />,
      host.transport,
    );
    try {
      await ready.promise;
      expect(host.sends).toBe(1);
      const first = root.nodeId("1041");
      const third = root.nodeId("1043");
      const alerts = root.nodeId("alerts");
      if (!first || !third || !alerts) throw new Error("Missing target");
      rows = 0;
      host.emit({ type: "press", nodeId: third });
      expect(rows).toBe(strategy === "parent" ? 4 : 2);
      const ops = JSON.parse(host.lines[1] ?? "{}").patch;
      expect(ops).toHaveLength(2);
      expect(ops[0]).toMatchObject({
        op: "set",
        id: first,
        node: { props: { access: { selected: false } } },
      });
      expect(ops[1]).toMatchObject({
        op: "set",
        id: third,
        node: { props: { access: { selected: true } } },
      });
      host.emit({ type: "press", nodeId: third });
      expect(host.sends).toBe(2);
      rows = 0;
      host.emit({ type: "press", nodeId: alerts });
      expect(rows).toBe(strategy === "parent" ? 4 : 0);
      expect(host.sends).toBe(3);
      expect(host.lines[2]).toContain("Alerts off");
      const snapshot = root.lastTree();
      host.emit({ type: "resync", nodeId: "root", reason: "test" });
      expect(host.lines[3]).toBe(snapshot ?? "");
    } finally {
      root.unmount();
    }
  });
}

test("a legacy host gets complete trees and successive presses see the latest snapshot", async () => {
  const host = standIn({ patches: false, keep: true });
  const ready = Promise.withResolvers<void>();
  const root = render(
    <Queue strategy="keyed" ids={["1041", "1042"]} onReady={ready.resolve} onRow={() => {}} />,
    host.transport,
  );
  try {
    await ready.promise;
    for (const target of ["1042", "alerts", "alerts", "1041"]) {
      const nodeId = root.nodeId(target);
      if (!nodeId) throw new Error("Missing press target");
      host.emit({ type: "press", nodeId });
      expect(host.lines.at(-1)).toBe(root.lastTree() ?? "");
    }
    expect(host.lines).toHaveLength(5);
    expect(host.lines.at(-1)).toBe(host.lines[0]);
  } finally {
    root.unmount();
  }
});

test("a row can change its ID, batch an update and release all subscriptions on unmount", async () => {
  const host = standIn({ keep: true });
  const ready = Promise.withResolvers<void>();
  const store = createStore({ selected: "a", title: "Draft" });
  const listen = store.subscribeKey;
  const observing = new Set<string>();
  store.subscribeKey = (field, id, notify) => {
    const off = listen(field, id, notify);
    observing.add(id);
    return () => {
      observing.delete(id);
      off();
    };
  };
  let reads = 0;
  function ReusedRow() {
    const [id, setId] = useState("a");
    const selected = useSelected(store, "selected", id);
    const title = useStore(store, (state) => {
      reads++;
      return state.title;
    });
    useEffect(() => ready.resolve(), []);
    return (
      <View>
        <View testID="rebind" onPress={() => setId("b")} />
        <View
          testID="update"
          onPress={() =>
            store.batch(() => {
              store.setState({ selected: "c" });
              store.setState({ selected: "b", title: "Ready" });
            })
          }
        />
        <Text>{`${title} ${id} ${selected}`}</Text>
      </View>
    );
  }
  const root = render(<ReusedRow />, host.transport);
  try {
    await ready.promise;
    expect([...observing]).toEqual(["a"]);
    const rebind = root.nodeId("rebind");
    const update = root.nodeId("update");
    if (!rebind || !update) throw new Error("Missing commands");
    host.emit({ type: "press", nodeId: rebind });
    expect(host.lines[1]).toContain("Draft b false");
    expect([...observing]).toEqual(["b"]);
    host.emit({ type: "press", nodeId: update });
    expect(host.lines).toHaveLength(3);
    expect(host.lines[2]).toContain("Ready b true");
  } finally {
    root.unmount();
  }
  expect(observing.size).toBe(0);
  const before = reads;
  store.setState({ title: "Closed", selected: "a" });
  expect(reads).toBe(before);
});

test("windows share selection only by explicit store identity and detach independently", async () => {
  const shared = createStore({ selected: "a" });
  const other = createStore({ selected: "a" });
  function mount(store: typeof shared) {
    const ready = Promise.withResolvers<void>();
    const host = standIn({ keep: true });
    function Window() {
      const selected = useSelected(store, "selected", "b");
      useEffect(() => ready.resolve(), []);
      return (
        <View testID="toggle" onPress={() => store.setState({ selected: selected ? "a" : "b" })}>
          <Text>{selected ? "Selected" : "Idle"}</Text>
        </View>
      );
    }
    const root = render(<Window />, host.transport);
    function press(): void {
      const nodeId = root.nodeId("toggle");
      if (!nodeId) throw new Error("Toggle did not mount");
      host.emit({ type: "press", nodeId });
    }
    return { ready: ready.promise, root, host, press };
  }
  const main = mount(shared);
  const inspector = mount(shared);
  const independent = mount(other);
  try {
    await Promise.all([main.ready, inspector.ready, independent.ready]);
    main.press();
    expect(main.host.lines[1]).toContain("Selected");
    expect(inspector.host.lines[1]).toContain("Selected");
    expect(independent.host.sends).toBe(1);
    main.root.unmount();
    inspector.press();
    expect(inspector.host.lines[2]).toContain("Idle");
    expect(main.host.sends).toBe(2);
    independent.press();
    expect(independent.host.lines[1]).toContain("Selected");
    expect(shared.getState().selected).toBe("a");
    expect(other.getState().selected).toBe("b");
  } finally {
    for (const window of [main, inspector, independent]) window.root.unmount();
  }
});

test("a selector returning a new record can skip unrelated updates with a comparator", async () => {
  const host = standIn({ keep: true });
  const ready = Promise.withResolvers<void>();
  const store = createStore({ title: "Main", total: 0, selected: 0 });
  let renders = 0;
  function Readout() {
    const value = useStore(
      store,
      ({ title }) => ({ title }),
      (a, b) => a.title === b.title,
    );
    const selected = useSelected(store, "selected", Number.NaN);
    renders++;
    useEffect(() => ready.resolve(), []);
    return (
      <View>
        <View testID="tick" onPress={() => store.setState(({ total }) => ({ total: total + 1 }))} />
        <View
          testID="choose"
          onPress={() => store.setState({ title: "Inspector", selected: Number.NaN })}
        />
        <Text>
          {value.title} {String(selected)}
        </Text>
      </View>
    );
  }
  const root = render(<Readout />, host.transport);
  try {
    await ready.promise;
    const tick = root.nodeId("tick");
    const choose = root.nodeId("choose");
    if (!tick || !choose) throw new Error("Missing press target");
    host.emit({ type: "press", nodeId: tick });
    expect(store.getState().total).toBe(1);
    expect(renders).toBe(1);
    expect(host.sends).toBe(1);
    host.emit({ type: "press", nodeId: choose });
    expect(renders).toBe(2);
    expect(JSON.parse(host.lines[1] ?? "{}").patch[0].node.children.join("")).toBe(
      "Inspector true",
    );
    host.emit({ type: "press", nodeId: tick });
    expect(renders).toBe(2);
  } finally {
    root.unmount();
  }
});
