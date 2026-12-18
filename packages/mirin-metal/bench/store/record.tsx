/** Emit a tree and real two-set patches for the Rust patch replay measurement. */
import { render } from "../../src/index.ts";
import { standIn } from "../lib/standin.ts";
import { buildId, Queue } from "./queue.tsx";

const rows = Number(Bun.argv[2] ?? 2500);
if (!Number.isSafeInteger(rows) || rows < 6) throw new Error("Expected at least six rows");
const workload = Bun.argv[3] ?? "position";
if (workload !== "position" && workload !== "distance") throw new Error("Unknown replay workload");
const ids = Array.from({ length: rows }, (_, index) => buildId(index));
const host = standIn({ keep: true });
const ready = Promise.withResolvers<void>();
const root = render(
  <Queue strategy="keyed" ids={ids} onRow={() => {}} onReady={ready.resolve} />,
  host.transport,
);
try {
  await ready.promise;
  // Either move between neighbors at three positions, or vary the distance from the first row.
  const middle = Math.floor(rows / 2);
  const steps =
    workload === "distance"
      ? [1, 0, middle, 0, rows - 1, 0]
      : [1, 0, middle, middle + 1, middle, rows - 2, rows - 1, rows - 2];
  for (const index of steps) {
    const nodeId = root.nodeId(buildId(index));
    if (!nodeId) throw new Error(`Missing row ${index}`);
    host.emit({ type: "press", nodeId });
  }
  if (host.sends !== 1 + steps.length) throw new Error("Expected a tree and one patch per press");
  for (const line of host.lines) console.log(line);
} finally {
  root.unmount();
}
