import { expect, test } from "bun:test";
import { standIn } from "../bench/lib/standin.ts";
import { render, Text, type Updater, type UpdateStatus, useUpdater } from "../src/index.ts";

test("useUpdater redraws a component when the status changes", async () => {
  let status: UpdateStatus = { kind: "current", checkedAt: null };
  const listeners = new Set<() => void>();
  const updater = {
    status: () => status,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  } as unknown as Updater;
  const Line = () => <Text>{useUpdater(updater).kind}</Text>;
  const host = standIn({ keep: true });
  const root = render(<Line />, host.transport);
  while (listeners.size === 0) await Bun.sleep(1);
  status = { kind: "ready", release: "0.2.0" };
  for (const listener of listeners) listener();
  while (host.lines.length < 2) await Bun.sleep(1);
  expect(host.lines[0]).toContain("current");
  expect(host.lines[1]).toContain("ready");
  root.unmount();
  while (listeners.size > 0) await Bun.sleep(1);
});
