/** Opt in with MIRIN_METAL_TEST_HOST. Optionally supply a second build as MIRIN_METAL_REFERENCE_HOST. */
import { expect, test } from "bun:test";
import { buildId, Queue, type Strategy, strategies } from "../bench/store/queue.tsx";
import { type NativeEvent, render, spawnNativeHost } from "../src/index.ts";

const binary = process.env.MIRIN_METAL_TEST_HOST;
const reference = process.env.MIRIN_METAL_REFERENCE_HOST;
type Settled = Extract<NativeEvent, { type: "settled" }>;

async function scenes(path: string, strategy: Strategy, refuse = false): Promise<string[]> {
  const host = spawnNativeHost(path, {
    title: "Build queue",
    width: 340,
    height: 320,
    env: { MIRIN_METAL_CHECK: "1", MIRIN_METAL_TRACE: "1", MIRIN_METAL_TRACE_SCENE: "1" },
    onStderr(line) {
      if (line.startsWith("[mirin-metal trace]") || (refuse && line.includes("patch refused")))
        return;
      console.error(line);
    },
  });
  const ready = Promise.withResolvers<void>();
  const protocol = Promise.withResolvers<void>();
  const exited = Promise.withResolvers<void>();
  host.onExit(() => exited.resolve());
  const presses: string[] = [];
  const lines: string[] = [];
  let resyncs = 0;
  let answer: ReturnType<typeof Promise.withResolvers<Settled>> | undefined;
  host.onEvent((event) => {
    if (event.type === "protocol") {
      if (event.patches === 1 && event.settle) protocol.resolve();
      else protocol.reject(new Error("Host must support patches and settle"));
    }
    if (event.type === "press") presses.push(event.nodeId);
    if (event.type === "resync") resyncs++;
    if (event.type === "settled") answer?.resolve(event);
  });
  host.onClose(() => {
    const error = new Error("Host closed during scene check");
    protocol.reject(error);
    answer?.reject(error);
  });
  const send = host.send.bind(host);
  host.send = (line) => {
    lines.push(line);
    if (refuse && lines.length === 2) {
      // A well-formed op with a missing target forces the host to undo both sets and ask again.
      const { patch } = JSON.parse(line) as { patch: unknown[] };
      send(JSON.stringify({ patch: [...patch, { op: "remove", id: "missing" }] }));
    } else send(line);
  };
  const ids = Array.from({ length: 2500 }, (_, i) => buildId(i));
  async function settle(): Promise<string> {
    // Each press and each resync is answered synchronously by the driver.
    for (let round = 0; round < 8; round++) {
      const before = lines.length;
      answer = Promise.withResolvers<Settled>();
      host.simulate({ kind: "settle" });
      const result = await answer.promise;
      if (!result.quiet || !result.scene) throw new Error("Missing settled scene");
      if (before === lines.length) return result.scene;
    }
    throw new Error("Queue did not settle");
  }
  try {
    // Start from a negotiated host even on a cold machine that exceeds the legacy timeout.
    await protocol.promise;
    const root = render(
      <Queue strategy={strategy} ids={ids} onRow={() => {}} onReady={ready.resolve} />,
      host,
    );
    await ready.promise;
    const snapshots = [await settle()];
    const list = root.nodeId("builds");
    if (!list) throw new Error("Missing scroll view");
    const press = async (target: string): Promise<void> => {
      const id = root.nodeId(target);
      if (!id) throw new Error(`Missing ${target}`);
      host.simulate({ kind: "click", id });
      snapshots.push(await settle());
      expect(presses.shift()).toBe(id);
    };
    await press(buildId(2));
    await press(buildId(2));
    await press("alerts");
    // Cross many React groups and select a row the host initially had off screen.
    host.simulate({ kind: "scroll", id: list, dy: 100_000 });
    snapshots.push(await settle());
    await press(buildId(ids.length - 1));
    host.simulate({ kind: "scroll", id: list, dy: -100_000 });
    snapshots.push(await settle());
    await press(buildId(0));
    await press("alerts");
    expect(resyncs).toBe(refuse ? 1 : 0);
    expect(lines.length).toBe(refuse ? 7 : 6);
    expect(snapshots[1]).not.toEqual(snapshots[0]);
    expect(snapshots[2]).toEqual(snapshots[1]);
    expect(snapshots[3]).not.toEqual(snapshots[2]);
    expect(snapshots[4]).not.toEqual(snapshots[3]);
    expect(snapshots[5]).not.toEqual(snapshots[4]);
    expect(snapshots[6]).not.toEqual(snapshots[3]);
    expect(snapshots.at(-1)).toEqual(snapshots[0]);
    return snapshots;
  } finally {
    host.close();
    await exited.promise;
  }
}

test.skipIf(!binary)(
  "store updates match parent state in sumi, including full-tree recovery",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const baseline = await scenes(reference ?? binary, "parent");
    for (const strategy of reference ? strategies : strategies.slice(1))
      expect(await scenes(binary, strategy)).toEqual(baseline);
    expect(await scenes(binary, "keyed", true)).toEqual(baseline);
  },
  30_000,
);
