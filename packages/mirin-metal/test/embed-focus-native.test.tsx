/** Run with MIRIN_METAL_TEST_HOST on macOS or Linux. The embed's socket
 * thread needs a real host. A producer is unnecessary for keyboard routing. */
import { expect, test } from "bun:test";
import { useState } from "react";
import { Embed, render, spawnNativeHost, Text, View } from "../src/index.ts";

const binary = process.env.MIRIN_METAL_TEST_HOST;
const supported = process.platform === "darwin" || process.platform === "linux";

test.skipIf(!binary || !supported)(
  "a tab title patch preserves page focus and shortcuts until a press outside, a new producer or a trap",
  async () => {
    if (!binary) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binary, {
      width: 500,
      height: 300,
      env: { MIRIN_METAL_CHECK: "1" },
    });
    let settled: ((quiet: boolean) => void) | undefined;
    host.onEvent((event) => {
      if (event.type === "settled") settled?.(event.quiet);
    });
    host.onExit(() => settled?.(false));
    async function settle() {
      const quiet = await new Promise<boolean>((resolve) => {
        settled = resolve;
        host.simulate({ kind: "settle" });
      });
      expect(quiet).toBe(true);
    }
    const heard: string[] = [];
    let change: (value: string) => void = () => {};
    function Shell() {
      const [title, setTitle] = useState("Before");
      change = setTitle;
      const socket = title === "Replacement" ? "two" : "one";
      return (
        <View style={{ flex: 1 }} onWindowKeyDown={({ key }) => heard.push(key)}>
          <Embed
            socket={`/nonexistent/mirin-test-${socket}.sock`}
            passKeys={["escape"]}
            style={{ width: 200, height: 100 }}
          />
          <Text>{title}</Text>
          {title === "Dialog" ? <View focusTrap /> : null}
        </View>
      );
    }
    const root = render(<Shell />, host);
    const press = (x: number) => {
      host.simulate({ kind: "down", x, y: 30 });
      host.simulate({ kind: "up" });
    };
    const key = (keystroke: string) => host.simulate({ kind: "key", keystroke });
    async function update(title: string) {
      change(title);
      const deadline = performance.now() + 2000;
      while (!root.lastTree()?.includes(title) && performance.now() < deadline) await Bun.sleep(5);
      expect(root.lastTree()).toContain(title);
      await settle();
    }
    try {
      await update("Before");
      press(30);
      key("k");
      await settle();
      expect(heard).toEqual([]);
      await update("After");
      key("k");
      key("escape");
      await settle();
      expect(heard.splice(0)).toEqual(["escape"]);
      press(300);
      key("k");
      await settle();
      expect(heard.splice(0)).toEqual(["k"]);
      for (const title of ["Dialog", "Replacement"]) {
        await update("Before");
        press(30);
        await settle();
        await update(title);
        key("k");
        await settle();
        expect(heard.splice(0)).toEqual(["k"]);
      }
    } finally {
      root.unmount();
      host.close();
    }
  },
  15_000,
);
