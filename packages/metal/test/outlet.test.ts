import { expect, test } from "bun:test";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { spawnNativeHost } from "../src/host.ts";
import { finishLine, putByte, putCount, putText, startLine } from "../src/lib/line.ts";
import { markWrites, sendLine } from "../src/lib/outlet.ts";
import type { NativeTransport } from "../src/types.ts";

/** Line `number`, written in the buffer every line shares: far more than a pipe holds. */
function longLine(number: number): Uint8Array {
  startLine();
  for (let index = 0; index < 40_000; index += 1) {
    putCount(number * 100_000 + index);
    putByte(44);
  }
  return finishLine();
}

test.skipIf(process.platform === "win32")(
  "a host slow to read gets every line as it was written",
  async () => {
    const dir = mkdtempSync(join(tmpdir(), "mirin-outlet-"));
    try {
      const script = join(dir, "host");
      const got = join(dir, "got");
      writeFileSync(
        script,
        `#!/bin/sh\nsleep 0.3\nhead -n 8 > "${got}.part"\nmv "${got}.part" "${got}"\n`,
      );
      chmodSync(script, 0o755);
      const host = spawnNativeHost(script, { onStderr: () => {} });
      let expected = "";
      for (let number = 1; number <= 8; number += 1) {
        const line = longLine(number);
        expected += Buffer.from(line).toString();
        sendLine(host, line);
      }
      await new Promise((resolve) => host.onExit(resolve));
      expect(existsSync(got)).toBe(true);
      expect(readFileSync(got, "utf8") === expected).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  },
);

test("only a transport that says so is given bytes, and not once its send was replaced", () => {
  const sent: string[] = [];
  const written: string[] = [];
  const transport: NativeTransport = {
    send: (line) => void sent.push(line),
    onEvent() {},
    onClose() {},
    simulate() {},
    close() {},
  };
  const say = (text: string): void => {
    startLine();
    putText(text);
    sendLine(transport, finishLine());
  };
  say("one");
  markWrites(transport, (line) => void written.push(Buffer.from(line).toString()));
  say("two");
  transport.send = (line) => void sent.push(`heard ${line}`);
  say("three");
  expect(sent).toEqual(["one", "heard three"]);
  expect(written).toEqual(["two\n"]);
});
