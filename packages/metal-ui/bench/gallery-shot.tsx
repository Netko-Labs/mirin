/**
 * Pictures of the gallery on a real host: the page, then with a menu, a
 * select and a dialog open, on both sides, light and dark. For looking at,
 * not a check (the layouts are the engine's gates' business).
 *
 *   dashi-comp --backend winit --no-xwayland -c "bun bench/gallery-shot.tsx <host> <out-dir>"
 *
 * Captures through the nested compositor's IPC (`capture`), so it needs to
 * run as that compositor's session client.
 */

import { mkdirSync } from "node:fs";
import { connect } from "node:net";
import { join } from "node:path";
import { type NativeHostTransport, type NativeRoot, render, spawnNativeHost } from "@mirinjs/metal";
import { Gallery } from "../gallery/main.tsx";

const [binary, out] = Bun.argv.slice(2);
if (!binary || !out) {
  console.error("usage: bun bench/gallery-shot.tsx <host> <out-dir>");
  process.exit(2);
}
mkdirSync(out, { recursive: true });

const socket = connect(process.env.DASHI_COMP_SOCKET ?? "");
const waiting = new Map<number, (value: unknown) => void>();
let buffered = "";
socket.on("data", (chunk) => {
  buffered += chunk.toString();
  for (let at = buffered.indexOf("\n"); at >= 0; at = buffered.indexOf("\n")) {
    const line = buffered.slice(0, at);
    buffered = buffered.slice(at + 1);
    const message = JSON.parse(line) as { id?: number; result?: unknown; error?: unknown };
    if (message.id !== undefined) waiting.get(message.id)?.(message.result ?? message.error);
  }
});
await new Promise<void>((done) => socket.on("connect", () => done()));
let next = 1;
function request(method: string, params: unknown): Promise<unknown> {
  const id = next++;
  return new Promise((resolve) => {
    waiting.set(id, resolve);
    socket.write(`${JSON.stringify({ id, method, params })}\n`);
  });
}

async function shoot(mode: "light" | "dark"): Promise<void> {
  const settles: Array<() => void> = [];
  const transport: NativeHostTransport = spawnNativeHost(binary as string, {
    title: "metal-ui gallery",
    width: 1280,
    height: 900,
    env: { MIRIN_METAL_CHECK: "1" },
  });
  transport.onEvent((event) => {
    if (event.type === "settled") settles.shift()?.();
  });
  const root: NativeRoot = render(<Gallery mode={mode} />, transport);
  const settled = async (): Promise<void> => {
    for (let round = 0; round < 3; round += 1) {
      let waiter: () => void = () => {};
      const answer = new Promise<void>((resolve) => {
        waiter = resolve;
        settles.push(resolve);
      });
      transport.simulate({ kind: "settle" });
      const answered = await Promise.race([
        answer.then(() => true),
        Bun.sleep(30_000).then(() => false),
      ]);
      // Timed out: drop the waiter, or the next answer would go to it.
      if (!answered) settles.splice(settles.indexOf(waiter), 1);
      await Bun.sleep(0);
    }
  };
  const capture = async (name: string): Promise<void> => {
    await settled();
    await Bun.sleep(300);
    const path = join(out as string, `${mode}-${name}.png`);
    await request("capture", { path });
    console.log(path);
  };
  const open = async (testID: string): Promise<void> => {
    transport.simulate({ kind: "click", id: root.nodeId(testID) ?? "" });
    await settled();
  };
  const close = async (): Promise<void> => {
    transport.simulate({ kind: "key", keystroke: "escape" });
    await settled();
  };
  await capture("page");
  for (const side of ["styled", "classes"]) {
    for (const part of ["menu", "select", "dialog"]) {
      await open(`${side}-${part}`);
      await capture(`${side}-${part}`);
      await close();
    }
  }
  root.unmount();
  transport.close();
  await Bun.sleep(300);
}

await shoot("light");
await shoot("dark");
socket.end();
process.exit(0);
