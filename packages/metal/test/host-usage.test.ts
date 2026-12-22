import { expect, test } from "bun:test";
import { hostRssMiB, hostTicks, parseUsage } from "../bench/lib/host-usage.ts";

test("Darwin CPU time keeps hundredths, minutes and optional hours", () => {
  expect(parseUsage("  0:00.01  1536\n")).toEqual({ ticks: 1, rss: 1.5 });
  expect(parseUsage("123:09.42 1024").ticks).toBe(738942);
  expect(parseUsage("1:03:15.99 1024").ticks).toBe(379599);
  for (const bad of ["", "TIME RSS", "0:00.00", "1:64.20 1"]) {
    expect(() => parseUsage(bad)).toThrow("Expected CPU time");
  }
});

test.skipIf(process.platform !== "darwin" && process.platform !== "linux")(
  "the benchmark reads a real process",
  () => {
    expect(hostTicks(process.pid)).toBeGreaterThanOrEqual(0);
    expect(hostRssMiB(process.pid)).toBeGreaterThan(0);
  },
);
