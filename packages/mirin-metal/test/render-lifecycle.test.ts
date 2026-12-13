import { expect, test } from "bun:test";
import { createElement, useEffect } from "react";

import { View } from "../src/components.ts";
import { HOST_WORD_MS, markAnnounces } from "../src/lib/handshake.ts";
import { render } from "../src/render.ts";
import type { NativeEvent, NativeTransport } from "../src/types.ts";
import { useHideWindowControls } from "../src/window-controls.ts";

function fixture() {
  const ready = Promise.withResolvers<void>();
  let cleanups = 0;
  let presses = 0;
  let closes = 0;
  const lines: string[] = [];
  const events: Array<(event: NativeEvent) => void> = [];
  const closed: Array<() => void> = [];
  const exit = (): void => {
    for (const listener of closed) listener();
  };
  const transport: NativeTransport = {
    send(line) {
      lines.push(line);
    },
    onEvent(listener) {
      events.push(listener);
    },
    onClose(listener) {
      closed.push(listener);
    },
    close() {
      closes++;
      exit();
    },
    simulate() {},
  };
  function App() {
    useHideWindowControls(true);
    useEffect(() => {
      ready.resolve();
      return () => {
        cleanups++;
      };
    }, []);
    return createElement(View, {
      testID: "tap",
      onPress: () => {
        presses++;
      },
    });
  }
  const emit = (event: NativeEvent): void => {
    for (const listener of events) listener(event);
  };
  return {
    transport,
    element: createElement(App),
    ready: ready.promise,
    lines,
    exit,
    emit,
    counts: () => ({ cleanups, presses, closes }),
  };
}

test("host exit cleans up the React root and ignores late events without closing again", async () => {
  const app = fixture();
  const root = render(app.element, app.transport);
  app.emit({ type: "protocol", nodeId: "root", patches: 1, windowControls: true });
  await app.ready;
  const id = root.nodeId("tap");
  if (!id) throw new Error("Expected mounted press target");
  expect(app.lines).toContain('{"windowControls":false}');
  const sent = [...app.lines];
  app.exit();
  expect(root.nodeId("tap")).toBeUndefined();
  expect(app.counts()).toEqual({ cleanups: 1, presses: 0, closes: 0 });
  app.emit({ type: "press", nodeId: id });
  app.emit({ type: "resync", nodeId: "root", reason: "late" });
  root.unmount();
  app.exit();
  expect(app.counts()).toEqual({ cleanups: 1, presses: 0, closes: 0 });
  expect(app.lines).toEqual(sent);
});

test("explicit unmount closes once even when close notifies synchronously", async () => {
  const app = fixture();
  const root = render(app.element, app.transport);
  await app.ready;
  root.unmount();
  app.exit();
  root.unmount();
  expect(app.counts()).toEqual({ cleanups: 1, presses: 0, closes: 1 });
});

test("host exit during negotiation discards the held tree", async () => {
  const app = fixture();
  render(app.element, markAnnounces(app.transport));
  await app.ready;
  app.exit();
  await Bun.sleep(HOST_WORD_MS + 10);
  app.emit({ type: "protocol", nodeId: "root", patches: 1 });
  expect(app.lines).toEqual([]);
  expect(app.counts().cleanups).toBe(1);
});
