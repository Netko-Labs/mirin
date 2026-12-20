import { expect, test } from "bun:test";
import { createElement, createRef } from "react";
import { TextInput } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { render } from "../src/render.ts";
import type { NativeEvent, NativeTransport, TextInputHandle } from "../src/types.ts";

// A field's editing menu: `TextInputHandle.edit()` asks the host to cut,
// copy, paste or select all in the field, only of a host that says it takes
// `fieldEdits` (an older one would refuse the line).

function fakeTransport(): NativeTransport & { sent: string[]; emit(event: NativeEvent): void } {
  const listeners: Array<(event: NativeEvent) => void> = [];
  return {
    sent: [],
    send(line) {
      this.sent.push(line);
    },
    onEvent(listener) {
      listeners.push(listener);
    },
    onClose() {},
    simulate() {},
    emit(event) {
      for (const listener of listeners) listener(event);
    },
    close() {},
  };
}

async function editLines(protocol: NativeEvent): Promise<string[]> {
  const transport = fakeTransport();
  const field = createRef<TextInputHandle>();
  const root = render(
    createElement(TextInput, { ref: field, value: "Alex Kim", onChangeText: () => {} }),
    transport,
  );
  await Bun.sleep(25);
  transport.emit(protocol);
  await Bun.sleep(25);
  field.current?.edit("selectAll");
  field.current?.edit("copy");
  root.unmount();
  return transport.sent.filter((line) => line.startsWith('{"edit"'));
}

test("a host that takes them is asked to select all and copy in the field", async () => {
  const event = parseNativeEvent(
    JSON.stringify({ type: "protocol", nodeId: "root", patches: 1, fieldEdits: true }),
  );
  expect(event).toMatchObject({ fieldEdits: true });
  const lines = await editLines(event as NativeEvent);
  expect(lines.map((line) => JSON.parse(line).edit.command)).toEqual(["selectAll", "copy"]);
});

test("an older host is not asked", async () => {
  expect(await editLines({ type: "protocol", nodeId: "root", patches: 1 })).toEqual([]);
});
