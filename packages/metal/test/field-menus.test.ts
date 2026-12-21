import { expect, test } from "bun:test";
import { createElement } from "react";
import { TextInput, View } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { render } from "../src/render.ts";
import type { FieldMenuInfo, NativeEvent, NativeTransport } from "../src/types.ts";

// A field's right press (`onContextMenu`): said to a host whose protocol line
// says `fieldMenus`, left out for an older one (which refuses a field that
// names it); the host's event carries the offset nearest the pointer.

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

function mount(onField: (info: FieldMenuInfo) => void, onView: () => void) {
  const transport = fakeTransport();
  const root = render(
    createElement(
      View,
      { testID: "around", onContextMenu: onView },
      createElement(TextInput, {
        testID: "field",
        value: "a link here",
        onChangeText: () => {},
        onContextMenu: onField,
      }),
    ),
    transport,
  );
  return { transport, root };
}

const tree = (transport: { sent: string[] }): string =>
  transport.sent.findLast((line) => line.startsWith('{"type"')) ?? "";

test("a host that says fieldMenus is told of a field's onContextMenu, and its offset reaches the field", async () => {
  const heard: FieldMenuInfo[] = [];
  let around = 0;
  const { transport, root } = mount(
    (info) => heard.push(info),
    () => around++,
  );
  await Bun.sleep(25);
  const protocol = parseNativeEvent(
    JSON.stringify({ type: "protocol", nodeId: "root", patches: 1, fieldMenus: true }),
  );
  expect(protocol).toMatchObject({ fieldMenus: true });
  transport.emit(protocol as NativeEvent);
  await Bun.sleep(25);
  expect(tree(transport)).toContain('"onContextMenu":true');
  const id = root.nodeId("field") ?? "";
  const event = parseNativeEvent(
    JSON.stringify({ type: "contextmenu", nodeId: id, x: 40, y: 12, offset: 3, ctrl: true }),
  );
  expect(event).toMatchObject({ type: "contextmenu", offset: 3 });
  transport.emit(event as NativeEvent);
  expect(heard).toEqual([
    { x: 40, y: 12, offset: 3, modifiers: expect.objectContaining({ control: true }) },
  ]);
  expect(around).toBe(0);
  root.unmount();
});

test("an older host is not told of a field's onContextMenu; the view around it takes the right press", async () => {
  let around = 0;
  const { transport, root } = mount(
    () => {},
    () => around++,
  );
  await Bun.sleep(25);
  transport.emit({ type: "protocol", nodeId: "root", patches: 1 });
  await Bun.sleep(25);
  const sent = tree(transport);
  expect(sent).toContain('"type":"input"');
  expect(sent.match(/"onContextMenu":true/g)?.length ?? 0).toBe(1);
  transport.emit({ type: "contextmenu", nodeId: root.nodeId("around") ?? "", x: 4, y: 4 });
  expect(around).toBe(1);
  root.unmount();
});
