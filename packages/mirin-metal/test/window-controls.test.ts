/**
 * Hiding the window's controls (`useHideWindowControls`,
 * src/window-controls.ts): the `windowControls` line goes only to a host
 * that says it takes it, once per change, and the controls come back when
 * no mounted component hides them.
 */

import { describe, expect, test } from "bun:test";
import { createElement, type ReactNode, useState } from "react";
import { Text } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { render } from "../src/render.ts";
import type { NativeEvent, NativeTransport } from "../src/types.ts";
import { useHideWindowControls, WindowControls } from "../src/window-controls.ts";

interface FakeTransport extends NativeTransport {
  sent: string[];
  emit(event: NativeEvent): void;
}

function fakeTransport(): FakeTransport {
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

const nextCommit = () => Bun.sleep(25);
const controlsLines = (transport: FakeTransport): string[] =>
  transport.sent.filter((line) => line.startsWith('{"windowControls"'));

describe("hiding the window's controls", () => {
  test("the protocol line says whether the host takes it", () => {
    expect(
      parseNativeEvent('{"type":"protocol","nodeId":"root","patches":1,"windowControls":true}'),
    ).toEqual({ type: "protocol", nodeId: "root", patches: 1, windowControls: true });
    expect(
      parseNativeEvent('{"type":"protocol","nodeId":"root","patches":1,"windowControls":1}'),
    ).toEqual({ type: "protocol", nodeId: "root", patches: 1 });
  });

  test("a host that takes the line hears each change once, and one that doesn't hears none", () => {
    const sent: string[] = [];
    const controls = new WindowControls((line) => sent.push(line));
    const release = controls.hide();
    expect(sent).toEqual([]);
    // An older host: nothing is sent.
    controls.hear({ type: "protocol", nodeId: "root", patches: 1 });
    expect(sent).toEqual([]);
    // A host that takes it hears what the app wants now.
    controls.hear({ type: "protocol", nodeId: "root", patches: 1, windowControls: true });
    expect(sent).toEqual(['{"windowControls":false}']);
    // A second hider changes nothing; they show once both let go.
    const second = controls.hide();
    release();
    release();
    expect(sent).toEqual(['{"windowControls":false}']);
    second();
    expect(sent).toEqual(['{"windowControls":false}', '{"windowControls":true}']);
  });

  test("useHideWindowControls hides them while it says so, and they come back after", async () => {
    const transport = fakeTransport();
    let setHidden: (hidden: boolean) => void = () => {};
    let setMounted: (mounted: boolean) => void = () => {};
    const Sidebar = (): ReactNode => {
      const [hidden, set] = useState(true);
      setHidden = set;
      useHideWindowControls(hidden);
      return createElement(Text, null, hidden ? "hidden" : "shown");
    };
    const App = (): ReactNode => {
      const [mounted, set] = useState(true);
      setMounted = set;
      return mounted ? createElement(Sidebar) : null;
    };
    const root = render(createElement(App), transport);
    await nextCommit();
    expect(controlsLines(transport)).toEqual([]);

    transport.emit({ type: "protocol", nodeId: "root", patches: 1, windowControls: true });
    await nextCommit();
    expect(controlsLines(transport)).toEqual(['{"windowControls":false}']);

    setHidden(false);
    await nextCommit();
    expect(controlsLines(transport)).toEqual([
      '{"windowControls":false}',
      '{"windowControls":true}',
    ]);

    setHidden(true);
    await nextCommit();
    setMounted(false);
    await nextCommit();
    expect(controlsLines(transport).slice(2)).toEqual([
      '{"windowControls":false}',
      '{"windowControls":true}',
    ]);
    root.unmount();
  });
});
