/** Opt in with MIRIN_METAL_TEST_HOST pointing to a real native host. */
import { expect, test } from "bun:test";
import { useState } from "react";
import {
  NativeEventTimeline,
  render,
  spawnNativeHost,
  Text,
  TextInput,
  View,
} from "../src/index.ts";

const binary = process.env.MIRIN_METAL_TEST_HOST;

test.skipIf(!binary)(
  "check mode ignores the real pointer from the very first draw",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binary, {
      width: 1080,
      height: 700,
      env: { MIRIN_METAL_CHECK: "1" },
    });
    const ready = Promise.withResolvers<void>();
    let answer: ReturnType<typeof Promise.withResolvers<boolean>> | undefined;
    host.onEvent((event) => {
      if (event.type === "protocol") ready.resolve();
      if (event.type === "settled") answer?.resolve(event.quiet);
    });
    host.onClose(() => {
      ready.reject(new Error("No handshake"));
      answer?.resolve(false);
    });
    async function settle() {
      answer = Promise.withResolvers<boolean>();
      host.simulate({ kind: "settle" });
      expect(await answer.promise).toBe(true);
    }
    const hovers: boolean[] = [];
    // Put the simulated origin in the padding. A real pointer over the
    // window must never generate an enter/leave pair during startup.
    const root = render(
      <View style={{ flex: 1, padding: 4 }}>
        <View onHoverChange={(over) => hovers.push(over)} style={{ flex: 1 }} />
      </View>,
      host,
    );
    try {
      await ready.promise;
      await settle();
      expect(hovers).toEqual([]);
      host.simulate({ kind: "move", x: 100, y: 100 });
      await settle();
      expect(hovers).toEqual([true]);
      host.simulate({ kind: "move", x: 1, y: 1 });
      await settle();
      expect(hovers).toEqual([true, false]);
    } finally {
      root.unmount();
      host.close();
    }
  },
  12_000,
);

function Demo() {
  const [value, setValue] = useState("");
  return (
    <View style={{ flex: 1, padding: 10 }}>
      <TextInput testID="draft" value={value} onChangeText={setValue} style={{ height: 40 }} />
      <Text>{value.length} characters</Text>
    </View>
  );
}

test.skipIf(!binary)(
  "a native edit has inspectable bounds and reaches a subsequent frame",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const timeline = new NativeEventTimeline();
    const host = spawnNativeHost(binary, { timeline, env: { MIRIN_METAL_CHECK: "1" } });
    let settled: ((quiet: boolean) => void) | undefined;
    const ready = new Promise<string | undefined>((resolve, reject) => {
      host.onEvent((event) => {
        if (event.type === "protocol") resolve(event.hostVersion);
        if (event.type === "settled") settled?.(event.quiet);
      });
      host.onExit(() => {
        reject(new Error("No handshake"));
        settled?.(false);
      });
    });
    async function settle(): Promise<void> {
      const quiet = await new Promise<boolean>((resolve) => {
        settled = resolve;
        host.simulate({ kind: "settle" });
      });
      expect(quiet).toBe(true);
    }
    const root = render(<Demo />, host);
    try {
      expect(await ready).toMatch(/^\d+\.\d+\.\d+/);
      await settle();
      const id = root.nodeId("draft");
      if (!id) throw new Error("Missing draft");
      host.simulate({ kind: "settext", id, text: "private edit" });
      // Both the edit and the driver's new character count have to settle. The
      // frame is read from stderr, which can trail the settled event on stdout.
      const change = () => timeline.inspect(root, "draft").find(({ type }) => type === "change");
      const deadline = Date.now() + 5_000;
      do {
        await settle();
        await settle();
      } while (!change()?.frame && Date.now() < deadline);
      const entry = change();
      expect(entry?.nodeId).toBe(id);
      expect(entry?.bounds?.height).toBeGreaterThan(0);
      expect(entry?.frame?.latencyMs).toBeGreaterThanOrEqual(0);
      expect(entry?.frame?.frameMs).toBeGreaterThanOrEqual(0);
      expect(root.lastTree()).toContain("private edit");
      expect(JSON.stringify(timeline.entries())).not.toContain("private edit");
    } finally {
      root.unmount();
      host.close();
    }
  },
  20_000,
);
