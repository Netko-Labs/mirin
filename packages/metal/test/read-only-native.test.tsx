/** Opt in with MIRIN_METAL_TEST_HOST pointing to a real native host. */
import { expect, test } from "bun:test";
import { render, spawnNativeHost, TextInput, View } from "../src/index.ts";

const binaryPath = process.env.MIRIN_METAL_TEST_HOST;

test.skipIf(!binaryPath)(
  "a read-only field takes focus and selection, rejects edits and tabs to an editable field",
  async () => {
    if (!binaryPath) throw new Error("Set MIRIN_METAL_TEST_HOST");
    const host = spawnNativeHost(binaryPath, { env: { MIRIN_METAL_CHECK: "1" } });
    const changes: string[] = [];
    const focus: boolean[] = [];
    const selections: number[][] = [];
    // Capture the host's actual changes too. The driver independently drops late edits.
    const edited: string[] = [];
    let settled: ((quiet: boolean) => void) | undefined;
    const ready = new Promise<void>((resolve, reject) => {
      host.onEvent((event) => {
        if (event.type === "protocol") {
          if (event.readOnly) resolve();
          else reject(new Error("Host lacks readOnly"));
        }
        if (event.type === "change") edited.push(event.nodeId);
        if (event.type === "settled") settled?.(event.quiet);
      });
      host.onExit(() => {
        reject(new Error("Host exited before the handshake"));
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
    const root = render(
      <View>
        <TextInput
          testID="preview"
          readOnly
          multiline
          tabBehavior="insert"
          value="Draft"
          onFocusChange={({ focused }) => focus.push(focused)}
          onSelectionChange={({ start, end }) => selections.push([start, end])}
          onChangeText={(text) => changes.push(text)}
        />
        <TextInput testID="next" value="" onChangeText={(text) => changes.push(text)} />
      </View>,
      host,
    );
    try {
      await ready;
      await settle();
      const id = root.nodeId("preview");
      const next = root.nodeId("next");
      if (!id || !next) throw new Error("Missing fields");
      host.simulate({ kind: "focus", id });
      await settle();
      host.simulate({ kind: "key", keystroke: "home" });
      host.simulate({ kind: "key", keystroke: "shift-right" });
      await settle();
      expect(focus.at(-1)).toBe(true);
      expect(selections.at(-1)).toEqual([0, 1]);
      host.simulate({ kind: "settext", id, text: "replacement" });
      host.simulate({ kind: "inserttext", id, text: "inserted" });
      host.simulate({ kind: "type", text: "x" });
      host.simulate({ kind: "key", keystroke: "backspace" });
      await settle();
      expect(edited).toEqual([]);
      expect(changes).toEqual([]);
      expect(selections.at(-1)).toEqual([0, 1]);
      host.simulate({ kind: "key", keystroke: "tab" });
      await settle();
      host.simulate({ kind: "type", text: "y" });
      await settle();
      expect(focus.at(-1)).toBe(false);
      expect(edited).toEqual([next]);
      expect(changes).toEqual(["y"]);
    } finally {
      root.unmount();
      host.close();
    }
  },
  20_000,
);
