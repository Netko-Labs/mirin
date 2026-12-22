/**
 * The window's scale factor: the host's `scale` line parsed, and
 * `useWindowScale()` null until the host says, then following it.
 */

import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { Text } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { render } from "../src/render.ts";
import { useWindowScale } from "../src/scale.ts";
import type { NativeEvent, NativeTransport } from "../src/types.ts";

function fakeTransport(): NativeTransport & { emit(event: NativeEvent): void } {
  const listeners: Array<(event: NativeEvent) => void> = [];
  return {
    send() {},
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

describe("the window's scale", () => {
  test("a scale line is parsed, and junk is not", () => {
    expect(parseNativeEvent('{"type":"scale","nodeId":"root","scale":1.75}')).toEqual({
      type: "scale",
      nodeId: "root",
      scale: 1.75,
    });
    expect(parseNativeEvent('{"type":"scale","nodeId":"root","scale":0}')).toBeNull();
    expect(parseNativeEvent('{"type":"scale","nodeId":"root","scale":"2"}')).toBeNull();
    expect(parseNativeEvent('{"type":"scale","nodeId":"x","scale":2}')).toBeNull();
  });

  test("useWindowScale is null until the host says, then follows it", async () => {
    const transport = fakeTransport();
    const seen: Array<number | null> = [];
    const Probe = () => {
      const scale = useWindowScale();
      seen.push(scale);
      return createElement(Text, null, String(scale));
    };
    const root = render(createElement(Probe), transport);
    await nextCommit();
    expect(seen.at(-1)).toBeNull();
    transport.emit({ type: "scale", nodeId: "root", scale: 1.75 });
    await nextCommit();
    expect(seen.at(-1)).toBe(1.75);
    // The same scale again renders nothing again.
    const renders = seen.length;
    transport.emit({ type: "scale", nodeId: "root", scale: 1.75 });
    await nextCommit();
    expect(seen.length).toBe(renders);
    transport.emit({ type: "scale", nodeId: "root", scale: 2 });
    await nextCommit();
    expect(seen.at(-1)).toBe(2);
    root.unmount();
  });
});
