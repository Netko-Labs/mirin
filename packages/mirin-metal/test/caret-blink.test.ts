/**
 * The caret's blink, the host's (`setCaretBlink`, the `caretBlink` spawn
 * option): a host starts with it off when asked, and hears each change as
 * a `caretBlink` line.
 */

import { expect, test } from "bun:test";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { spawnNativeHost } from "../src/host.ts";

const WORD = '{"type":"protocol","nodeId":"root","patches":1,"caretBlink":true}';

/** A stand-in host: writes the `MIRIN_METAL_CARET_BLINK` it was started with and the lines it hears. */
async function standIn(
  options: Parameters<typeof spawnNativeHost>[1],
  send: (host: ReturnType<typeof spawnNativeHost>) => void,
): Promise<{ started: string; heard: string }> {
  const dir = mkdtempSync(join(tmpdir(), "mirin-caret-"));
  try {
    const script = join(dir, "host");
    writeFileSync(
      script,
      `#!/bin/sh\nprintf '%s' "$MIRIN_METAL_CARET_BLINK" > "${dir}/started"\nprintf '%s\\n' '${WORD}'\ncat > "${dir}/heard"\n`,
    );
    chmodSync(script, 0o755);
    const host = spawnNativeHost(script, options);
    await new Promise<void>((heard) =>
      host.onEvent((event) => {
        if (event.type === "protocol" && event.caretBlink === true) heard();
      }),
    );
    send(host);
    const closed = new Promise<void>((resolve) => host.onClose(resolve));
    await Bun.sleep(50);
    host.close();
    await closed;
    return {
      started: await Bun.file(join(dir, "started")).text(),
      heard: await Bun.file(join(dir, "heard")).text(),
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a host starts with the blink off when asked, and on otherwise", async () => {
  const off = await standIn({ caretBlink: false }, () => {});
  expect(off.started).toBe("0");
  const on = await standIn({ caretBlink: true, env: { MIRIN_METAL_CARET_BLINK: "" } }, () => {});
  expect(on.started).toBe("");
});

test("a host hears each change as a line", async () => {
  const { heard } = await standIn({}, (host) => {
    host.setCaretBlink(false);
    host.setCaretBlink(true);
  });
  expect(heard).toBe('{"caretBlink":false}\n{"caretBlink":true}\n');
});
