/**
 * NODE_ENV=production bun bench/store/native.tsx <release-host> <strategy> [runs]
 *
 * One simulated press at a time. Time receipt in Bun to the first render trace
 * after that patch was applied, including stderr delivery. No display timestamp.
 */
import { render, spawnNativeHost } from "../../src/index.ts";
import { buildId, Queue, strategies } from "./queue.tsx";

const binary = Bun.argv[2];
const strategy = strategies.find((name) => name === Bun.argv[3]);
const runs = Number(Bun.argv[4] ?? 100);
if (
  !binary ||
  !strategy ||
  !Number.isSafeInteger(runs) ||
  runs <= 0 ||
  process.env.NODE_ENV !== "production"
) {
  throw new Error(
    "Use production React, a release host, a queue strategy and a positive run count",
  );
}

const ready = Promise.withResolvers<void>();
const mounted = Promise.withResolvers<void>();
const settled = Promise.withResolvers<void>();
const exited = Promise.withResolvers<void>();
interface Press {
  id: string;
  received: number;
  sent: number;
  appliedMs: number | undefined;
  frame: ReturnType<typeof Promise.withResolvers<number>>;
}
let pending: Press | undefined;
const host = spawnNativeHost(binary, {
  title: "Build queue",
  width: 340,
  height: 320,
  env: { MIRIN_METAL_CHECK: "0", MIRIN_METAL_TRACE: "1" },
  onStderr(line) {
    if (!line.startsWith("[mirin-metal trace]")) {
      console.error(line);
      return;
    }
    if (!pending?.sent) return;
    const applied = / patch applied \(2 ops\) in (\d+\.\d+)ms$/.exec(line);
    if (applied) pending.appliedMs = Number(applied[1]);
    if (
      pending.appliedMs !== undefined &&
      line.includes(" render ") &&
      line.includes("ms, frame ")
    ) {
      pending.frame.resolve(Bun.nanoseconds());
    }
  },
});
host.onExit(() => exited.resolve());
host.onEvent((event) => {
  if (event.type === "protocol") {
    if (event.patches === 1 && event.settle) ready.resolve();
    else ready.reject(new Error("Host must support patches and settle"));
  }
  if (event.type === "settled") {
    if (event.quiet) settled.resolve();
    else settled.reject(new Error("Window did not settle after mount"));
  }
  if (pending && event.type === "press") {
    if (pending.id !== event.nodeId || pending.received)
      pending.frame.reject(new Error("Unexpected press"));
    else pending.received = Bun.nanoseconds();
  }
  if (pending && event.type === "resync") pending.frame.reject(new Error("Patch rejected"));
});
const send = host.send.bind(host);
host.send = (line) => {
  if (pending) {
    if (!pending.received || pending.sent) pending.frame.reject(new Error("Unexpected send"));
    pending.sent = Bun.nanoseconds();
  }
  send(line);
};

async function wait<T>(promise: Promise<T>, stage: string): Promise<T> {
  const timeout = Promise.withResolvers<T>();
  const timer = setTimeout(() => {
    const missing = !pending
      ? stage
      : !pending.received
        ? "press"
        : !pending.sent
          ? "send"
          : pending.appliedMs === undefined
            ? "apply trace"
            : "render trace";
    timeout.reject(
      new Error(`${strategy}: no ${missing} during ${stage}. Keep the window visible.`),
    );
  }, 5000);
  try {
    return await Promise.race([promise, timeout.promise]);
  } finally {
    clearTimeout(timer);
  }
}

try {
  await wait(ready.promise, "handshake");
  const ids = Array.from({ length: 2500 }, (_, index) => buildId(index));
  const root = render(
    <Queue strategy={strategy} ids={ids} onRow={() => {}} onReady={mounted.resolve} />,
    host,
  );
  await wait(mounted.promise, "mount");
  // Only settle startup. In check mode frames wait for a settle command.
  host.simulate({ kind: "settle" });
  await wait(settled.promise, "initial settle");
  const targets = [root.nodeId(buildId(2)), root.nodeId(buildId(0))];
  const driverUs: number[] = [];
  const renderTraceUs: number[] = [];
  const hostApplyMs: number[] = [];
  // The next click depends on receipt of the previous render trace, so this
  // experiment tends to follow display cadence. It is a throughput check.
  const warmups = 24;
  for (let i = 0; i < warmups + runs; i++) {
    const id = targets[i % 2];
    if (!id) throw new Error("Missing build");
    pending = {
      id,
      received: 0,
      sent: 0,
      appliedMs: undefined,
      frame: Promise.withResolvers<number>(),
    };
    host.simulate({ kind: "click", id });
    const end = await wait(pending.frame.promise, `click ${i + 1}`);
    if (i >= warmups) {
      if (pending.appliedMs === undefined) throw new Error("No host apply time");
      hostApplyMs.push(pending.appliedMs);
      driverUs.push((pending.sent - pending.received) / 1000);
      renderTraceUs.push((end - pending.received) / 1000);
    }
    pending = undefined;
  }
  console.log(JSON.stringify({ strategy, runs, warmups, driverUs, hostApplyMs, renderTraceUs }));
} finally {
  host.close();
  await exited.promise;
}
