/**
 * bun bench/store.tsx [--rows=2500] [--runs=200] [--rounds=6]
 *
 * One fresh production Bun process per strategy keeps host IDs comparable.
 * The stand-in measures driver work only. Compare native scenes in test/store-native.test.tsx.
 */
import { measure, type Result, warmups } from "./store/measure.tsx";
import { type Strategy, strategies } from "./store/queue.tsx";

const args = Bun.argv.slice(2);
const option = (name: string): string | undefined =>
  args.find((arg) => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const rows = Number(option("rows") ?? 2500);
const runs = Number(option("runs") ?? 200);
const rounds = Number(option("rounds") ?? 6);
if (![rows, runs, rounds].every((n) => Number.isSafeInteger(n) && n > 0) || rows < 2) {
  throw new Error("Expected positive whole numbers and at least two rows");
}

function measurement(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}

function sample(value: unknown, rendered: number): value is Result["select"] {
  if (!value || typeof value !== "object") return false;
  const data = value as Record<string, unknown>;
  return (
    measurement(data.p50Us) &&
    measurement(data.p95Us) &&
    data.p50Us <= data.p95Us &&
    data.rowsRendered === rendered &&
    measurement(data.medianBytes) &&
    Number.isSafeInteger(data.medianBytes) &&
    data.medianBytes > 0
  );
}

function complete(value: unknown, strategy: Strategy): value is Result {
  if (!value || typeof value !== "object") return false;
  const data = value as Record<string, unknown>;
  return (
    data.strategy === strategy &&
    measurement(data.mountMs) &&
    measurement(data.heapMiB) &&
    sample(data.select, strategy === "parent" ? rows : 2) &&
    sample(data.alerts, strategy === "parent" ? rows : 0) &&
    data.lines === 1 + (runs + warmups) * 2 &&
    typeof data.digest === "string" &&
    /^[a-f0-9]{64}$/.test(data.digest)
  );
}

function runVariant(strategy: Strategy): Result {
  const run = Bun.spawnSync(
    [
      process.execPath,
      import.meta.path,
      `--rows=${rows}`,
      `--runs=${runs}`,
      `--variant=${strategy}`,
    ],
    { env: { ...process.env, NODE_ENV: "production" }, stderr: "inherit" },
  );
  if (!run.success) throw new Error(`${strategy} failed with status ${run.exitCode}`);
  const result: unknown = JSON.parse(run.stdout.toString());
  if (!complete(result, strategy)) throw new Error(`Incomplete benchmark for ${strategy}`);
  return result;
}

function median(values: number[]): number {
  values.sort((a, b) => a - b);
  const mid = Math.floor(values.length / 2);
  const next = values[mid] as number;
  return values.length % 2 ? next : ((values[mid - 1] as number) + next) / 2;
}

function summarize(results: Result[], strategy: Strategy): Result {
  const entries = results.filter((entry) => entry.strategy === strategy);
  const first = entries[0] as Result;
  function timing(kind: "select" | "alerts"): Result["select"] {
    return {
      ...first[kind],
      p50Us: median(entries.map((entry) => entry[kind].p50Us)),
      p95Us: median(entries.map((entry) => entry[kind].p95Us)),
    };
  }
  return {
    ...first,
    select: timing("select"),
    alerts: timing("alerts"),
    mountMs: median(entries.map((entry) => entry.mountMs)),
    heapMiB: median(entries.map((entry) => entry.heapMiB)),
  };
}

const requested = option("variant");
const variant = strategies.find((name) => name === requested);
if (requested !== undefined && !variant) throw new Error("Unknown store strategy");
if (variant) {
  console.log(JSON.stringify(await measure(variant, rows, runs)));
} else {
  const results: Result[] = [];
  for (let round = 0; round < rounds; round++) {
    const start = round % strategies.length;
    for (const strategy of [...strategies.slice(start), ...strategies.slice(0, start)]) {
      results.push(runVariant(strategy));
    }
  }
  if (new Set(results.map(({ digest }) => digest)).size !== 1) {
    throw new Error("Wire records differ across strategies");
  }
  const medians = strategies.map((strategy) => summarize(results, strategy));
  console.log(
    JSON.stringify({ bun: Bun.version, rows, runs, warmups, rounds, medians, results }, null, 2),
  );
}
