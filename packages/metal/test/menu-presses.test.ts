import { expect, test } from "bun:test";
import { createElement } from "react";
import { View } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { render } from "../src/render.ts";
import type { NativeEvent, NativeTransport } from "../src/types.ts";

// A menu's rows chosen by letting the button go over them (`pressOnRelease`),
// and its outside handing a right press on (`passRightPress`): said to a host
// whose protocol line takes them, left out for an older one, which would
// refuse a tree that names them.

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

async function treeFor(protocol: NativeEvent): Promise<string> {
  const transport = fakeTransport();
  const root = render(
    createElement(
      View,
      null,
      createElement(View, { occlude: true, onContextMenu: () => {}, passRightPress: true }),
      createElement(View, { onPress: () => {}, pressOnRelease: true }),
    ),
    transport,
  );
  await Bun.sleep(25);
  transport.emit(protocol);
  await Bun.sleep(25);
  root.unmount();
  return transport.sent.findLast((line) => line.startsWith('{"type"')) ?? "";
}

test("a host that takes them is told of a row's pressOnRelease and an outside's passRightPress", async () => {
  const event = parseNativeEvent(
    JSON.stringify({
      type: "protocol",
      nodeId: "root",
      patches: 1,
      pressOnRelease: true,
      passRightPress: true,
    }),
  );
  expect(event).toMatchObject({ pressOnRelease: true, passRightPress: true });
  const tree = await treeFor(event as NativeEvent);
  expect(tree).toContain('"pressOnRelease":true');
  expect(tree).toContain('"passRightPress":true');
});

test("an older host is told of neither", async () => {
  const tree = await treeFor({ type: "protocol", nodeId: "root", patches: 1 });
  expect(tree).toContain('"onPress":true');
  expect(tree).not.toContain("pressOnRelease");
  expect(tree).not.toContain("passRightPress");
});
