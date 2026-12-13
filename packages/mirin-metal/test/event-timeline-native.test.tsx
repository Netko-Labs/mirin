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
      // Let the host settle both its edit and the driver's new character count.
      await settle();
      await settle();
      const entry = timeline.inspect(root, "draft").find(({ type }) => type === "change");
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
