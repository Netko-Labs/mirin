import { heapStats } from "bun:jsc";
import { render } from "../../src/index.ts";
import { standIn } from "../lib/standin.ts";
import { buildId, Queue, type Strategy } from "./queue.tsx";

export const warmups = 24;

function percentile(samples: number[], fraction: number): number {
  const sorted = [...samples].sort((a, b) => a - b);
  return sorted[Math.ceil(fraction * samples.length) - 1] as number;
}

interface Sample {
  p50Us: number;
  p95Us: number;
  rowsRendered: number;
  medianBytes: number;
}

export interface Result {
  strategy: Strategy;
  mountMs: number;
  heapMiB: number;
  select: Sample;
  alerts: Sample;
  lines: number;
  digest: string;
}

/** Measure discrete presses up to the last send. Exclude node lookup and checking the wire. */
export async function measure(strategy: Strategy, rows: number, runs: number): Promise<Result> {
  const ids = Array.from({ length: rows }, (_, index) => buildId(index));
  const ready = Promise.withResolvers<void>();
  const host = standIn({ keep: true });
  let renders = 0;
  const started = Bun.nanoseconds();
  const root = render(
    <Queue strategy={strategy} ids={ids} onReady={ready.resolve} onRow={() => renders++} />,
    host.transport,
  );
  try {
    await ready.promise;
    const mountMs = (Bun.nanoseconds() - started) / 1e6;
    const node = (id: string): string => {
      const found = root.nodeId(id);
      if (!found) throw new Error(`No build ${id}`);
      return found;
    };
    const alerts = node("alerts");
    // Visit different parts of the list. Resolve test IDs outside both timed loops.
    const targets = Array.from({ length: warmups + runs }, (_, i) =>
      node(buildId(((i + 1) * (Math.floor(rows / 3) + 1)) % rows)),
    );
    const sample = (kind: "select" | "alerts"): Sample => {
      const times: number[] = [];
      const bytes: number[] = [];
      const expected = strategy === "parent" ? rows : kind === "select" ? 2 : 0;
      for (const [i, target] of targets.entries()) {
        const nodeId = kind === "select" ? target : alerts;
        const before = host.sends;
        renders = 0;
        const start = Bun.nanoseconds();
        host.emit({ type: "press", nodeId });
        const elapsed = (host.lastSendAt - start) / 1000;
        if (host.sends !== before + 1 || renders !== expected) {
          throw new Error(
            `${strategy} ${kind} sent ${host.sends - before} lines and drew ${renders} rows`,
          );
        }
        if (i < warmups) continue;
        times.push(elapsed);
        // All labels are ASCII. The stand-in records the JSON without a trailing newline.
        bytes.push((host.lines[before] as string).length);
      }
      return {
        p50Us: percentile(times, 0.5),
        p95Us: percentile(times, 0.95),
        rowsRendered: renders,
        medianBytes: percentile(bytes, 0.5),
      };
    };
    const select = sample("select");
    const header = sample("alerts");
    const hash = new Bun.CryptoHasher("sha256");
    for (const line of host.lines) hash.update(line).update("\n");
    // Collect after timing, with the list and wire record still live. This is JS heap, not RSS.
    Bun.gc(true);
    const heapMiB = heapStats().heapSize / 1024 ** 2;
    return {
      strategy,
      mountMs,
      heapMiB,
      select,
      alerts: header,
      lines: host.sends,
      digest: hash.digest("hex"),
    };
  } finally {
    root.unmount();
  }
}
