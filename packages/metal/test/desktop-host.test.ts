import { expect, test } from "bun:test";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { spawnNativeHost } from "../src/host.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";
import type { DesktopHostTransport } from "../src/types.ts";

const protocol = { type: "protocol", nodeId: "root", patches: 1, desktop: 1 } as const;

async function withHost(
  script: string[],
  exercise: (host: DesktopHostTransport) => Promise<void>,
): Promise<void> {
  const dir = mkdtempSync(join(tmpdir(), "mirin-desktop-"));
  const binary = join(dir, "host");
  try {
    writeFileSync(
      binary,
      ["#!/bin/sh", `printf '%s\\n' '${JSON.stringify(protocol)}'`, ...script].join("\n"),
    );
    chmodSync(binary, 0o755);
    const host = spawnNativeHost(binary, { deferred: true });
    try {
      await exercise(host);
    } finally {
      host.close();
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test.skipIf(process.platform === "win32")(
  "spawned host routes desktop replies separately from UI events and rejects on exit",
  async () => {
    await withHost(
      [
        "read -r line || exit 1",
        "read -r line || exit 2",
        `printf '%s\\n' '{"type":"desktop","id":2,"result":"balanced"}' '{"type":"desktop","id":1,"result":"text"}'`,
        "read -r line || exit 3",
      ],
      async (host) => {
        const events: unknown[] = [];
        host.onEvent((event) => {
          events.push(event);
        });
        expect(await Promise.all([host.desktop.readText(), host.desktop.powerMode()])).toEqual([
          "text",
          "balanced",
        ]);
        expect(events).toEqual([protocol]);
        await expect(host.desktop.openDialog()).rejects.toMatchObject({ code: "unavailable" });
      },
    );
  },
);

test.skipIf(process.platform === "win32")(
  "open and hide cannot overtake desktop requests waiting for negotiation",
  async () => {
    await withHost(
      [
        "read -r first && read -r second && read -r third && read -r fourth || exit 1",
        `[ "$first" = '{"desktop":{"id":1,"op":"focus"}}' ] || exit 2`,
        `[ "$second" = '{"open":{}}' ] || exit 3`,
        `[ "$third" = '{"desktop":{"id":2,"op":"focus"}}' ] || exit 4`,
        `[ "$fourth" = '{"hide":true}' ] || exit 5`,
        `printf '%s\\n' '{"type":"desktop","id":1,"error":"unavailable"}' '{"type":"desktop","id":2,"result":null}'`,
        "read -r line",
      ],
      async (host) => {
        const hidden = host.desktop.focus();
        host.open({});
        const visible = host.desktop.focus();
        host.hide();
        await Promise.all([
          expect(hidden).rejects.toMatchObject({ code: "unavailable" }),
          expect(visible).resolves.toBeUndefined(),
        ]);
      },
    );
  },
);

test("a failed write or flush rejects all pending requests, even during negotiation", async () => {
  for (const sync of [true, false]) {
    let writes = 0;
    const channel = desktopChannel(() => {
      if (++writes === 2) {
        if (sync) throw new Error("Pipe closed");
        return Promise.reject(new Error("Flush failed"));
      }
    });
    const requests = Promise.allSettled([
      channel.services.powerMode(),
      channel.services.readText(),
      channel.services.openDialog(),
    ]);
    channel.announce(1);
    for (const result of await requests) {
      expect(result).toMatchObject({ status: "rejected", reason: { code: "unavailable" } });
    }
    await expect(channel.services.focus()).rejects.toMatchObject({ code: "unavailable" });
  }
});

test("a silent or old host still receives its ordinary window commands", async () => {
  const lines: string[] = [];
  const channel = desktopChannel((line) => lines.push(line));
  const unsupported = channel.services.focus();
  channel.command('{"open":{}}');
  channel.announce(undefined);
  await expect(unsupported).rejects.toMatchObject({ code: "unsupported" });
  expect(lines).toEqual(['{"open":{}}']);
});
