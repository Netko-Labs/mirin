/** Whole-process CPU and resident memory for the desktop benchmarks. */
import { readFileSync } from "node:fs";
import { cpuMs } from "./procfs.ts";

/** Darwin ps reports cumulative CPU as [hours:]minutes:seconds.hundredths, RSS in KiB. */
export function parseUsage(output: string): { ticks: number; rss: number } {
  const fields = /^(?:(\d+):)?(\d+):([0-5]\d)\.(\d\d)\s+(\d+)$/.exec(output.trim());
  if (!fields) throw new Error("Expected CPU time and RSS from ps");
  const minutes = Number(fields[1] ?? 0) * 60 + Number(fields[2]);
  const ticks = (minutes * 60 + Number(fields[3])) * 100 + Number(fields[4]);
  return { ticks, rss: Number(fields[5]) / 1024 };
}

function processUsage(pid: number) {
  const result = Bun.spawnSync(["/bin/ps", "-p", String(pid), "-o", "time=", "-o", "rss="]);
  if (!result.success) throw new Error("Could not read host process " + pid);
  return parseUsage(result.stdout.toString());
}

/** User and system time across all threads in 10 ms ticks. */
export function hostTicks(pid: number): number {
  if (process.platform === "darwin") return processUsage(pid).ticks;
  const used = cpuMs(pid);
  if (!used) throw new Error("Could not read /proc CPU time for host " + pid);
  return used.own / 10;
}

export function hostRssMiB(pid: number): number {
  if (process.platform === "darwin") return processUsage(pid).rss;
  const status = readFileSync("/proc/" + pid + "/status", "utf8");
  return Number(status.match(/VmRSS:\s+(\d+)/)?.[1] ?? 0) / 1024;
}
