import { describe, expect, test } from "bun:test";
import { createElement, type RefObject } from "react";
import { Embed, Text, TextInput, View } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { viewHeadJson } from "../src/lib/view-props.ts";
import { render } from "../src/render.ts";
import type {
  AccessibilityActionInfo,
  EmbedHandle,
  FocusChangeInfo,
  NativeEvent,
  NativeTransport,
  TextInputHandle,
  ViewHandle,
} from "../src/types.ts";

interface FakeTransport extends NativeTransport {
  sent: string[];
  emit(event: NativeEvent): void;
}

function fakeTransport(): FakeTransport {
  const listeners: Array<(event: NativeEvent) => void> = [];
  return {
    sent: [],
    send(treeJson) {
      this.sent.push(treeJson);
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
const NEW: NativeEvent = {
  type: "protocol",
  nodeId: "root",
  patches: 1,
  focusCommands: true,
  focusEvents: true,
  accessRoles: true,
};
const OLD: NativeEvent = { type: "protocol", nodeId: "root", patches: 1 };

interface Heard {
  focus: Array<[string, FocusChangeInfo]>;
  steps: AccessibilityActionInfo[];
}

async function mounted(protocol: NativeEvent) {
  const transport = fakeTransport();
  const button: RefObject<ViewHandle | null> = { current: null };
  const field: RefObject<TextInputHandle | null> = { current: null };
  const heard: Heard = { focus: [], steps: [] };
  const root = render(
    createElement(
      View,
      null,
      createElement(View, {
        ref: button,
        testID: "button",
        focusable: true,
        onPress: () => {},
        onFocusChange: (event: FocusChangeInfo) => heard.focus.push(["button", event]),
      }),
      createElement(TextInput, {
        ref: field,
        testID: "field",
        value: "",
        onFocusChange: (event: FocusChangeInfo) => heard.focus.push(["field", event]),
      }),
      createElement(View, {
        testID: "volume",
        focusable: true,
        accessibilityRole: "slider",
        accessibilityValue: { min: 0, max: 10, now: 4 },
        onAccessibilityAction: (event: AccessibilityActionInfo) => heard.steps.push(event),
      }),
    ),
    transport,
  );
  await nextCommit();
  transport.emit(protocol);
  const id = (testID: string) => root.nodeId(testID) ?? "";
  return { transport, button, field, heard, root, id };
}

const linesAfterTree = (sent: string[]) =>
  sent.slice(sent.findLastIndex((line) => line.startsWith('{"type"')) + 1);

describe("focus from the driver", () => {
  test("a view's and a field's ref move the keyboard, after the tree that has them", async () => {
    const { transport, button, field, root, id } = await mounted(NEW);
    button.current?.focus({ visible: true });
    field.current?.focus();
    field.current?.blur();
    button.current?.blur();
    expect(linesAfterTree(transport.sent)).toEqual([
      JSON.stringify({ focus: { id: id("button"), visible: true } }),
      JSON.stringify({ focus: { id: id("field") } }),
      JSON.stringify({ blur: { id: id("field") } }),
      JSON.stringify({ blur: { id: id("button") } }),
    ]);
    root.unmount();
  });

  test("an embed's ref gives it the keyboard and takes it back", async () => {
    const transport = fakeTransport();
    const page: RefObject<EmbedHandle | null> = { current: null };
    const root = render(
      createElement(View, null, createElement(Embed, { ref: page, socket: "/run/page.sock" })),
      transport,
    );
    await nextCommit();
    transport.emit({ ...NEW, embedFocus: true });
    const tree = JSON.parse(transport.sent.findLast((line) => line.startsWith('{"type"')) ?? "");
    const id: string = tree.children[0].props.id;
    page.current?.focus();
    page.current?.blur();
    expect(linesAfterTree(transport.sent)).toEqual([
      JSON.stringify({ focus: { id } }),
      JSON.stringify({ blur: { id } }),
    ]);
    root.unmount();
  });

  test("a host that doesn't take the lines is sent none", async () => {
    const { transport, button, root } = await mounted(OLD);
    const before = transport.sent.length;
    button.current?.focus();
    button.current?.blur();
    expect(transport.sent.length).toBe(before);
    root.unmount();
  });
});

describe("focus events", () => {
  test("a host that sends them is told who listens, and the listener hears them", async () => {
    const { transport, heard, root, id } = await mounted(NEW);
    const tree = JSON.parse(root.lastTree() ?? "");
    expect(tree.children[0].props.onFocusChange).toBe(true);
    expect(tree.children[1].props.onFocusChange).toBe(true);
    transport.emit({ type: "focus", nodeId: id("button"), focused: true, visible: true });
    transport.emit({ type: "focus", nodeId: id("button"), focused: false, visible: false });
    transport.emit({ type: "focus", nodeId: id("field"), focused: true, visible: false });
    expect(heard.focus).toEqual([
      ["button", { focused: true, visible: true }],
      ["button", { focused: false, visible: false }],
      ["field", { focused: true, visible: false }],
    ]);
    root.unmount();
  });

  test("an older host is not told of the handler, which it would refuse", async () => {
    const { root } = await mounted(OLD);
    const tree = JSON.parse(root.lastTree() ?? "");
    expect(tree.children[0].props.onFocusChange).toBeUndefined();
    expect(tree.children[1].props.onFocusChange).toBeUndefined();
    expect(tree.children[2].props.onAccessAction).toBeUndefined();
    root.unmount();
  });

  test("the event is parsed whole or not at all", () => {
    expect(parseNativeEvent('{"type":"focus","nodeId":"4","focused":true,"visible":true}')).toEqual(
      { type: "focus", nodeId: "4", focused: true, visible: true },
    );
    // Let go, it shows no ring, whatever the line says.
    expect(
      parseNativeEvent('{"type":"focus","nodeId":"4","focused":false,"visible":true}'),
    ).toEqual({ type: "focus", nodeId: "4", focused: false, visible: false });
    expect(parseNativeEvent('{"type":"focus","nodeId":"4","focused":true}')).toBeNull();
  });
});

describe("a screen reader's steps", () => {
  test("reach onAccessibilityAction, told to a host that takes them", async () => {
    const { transport, heard, root, id } = await mounted(NEW);
    const tree = JSON.parse(root.lastTree() ?? "");
    expect(tree.children[2].props).toMatchObject({
      onAccessAction: true,
      access: { role: "slider", value: { min: 0, max: 10, now: 4 } },
    });
    transport.emit(
      parseNativeEvent(
        `{"type":"accessaction","nodeId":"${id("volume")}","value":"increment"}`,
      ) as NativeEvent,
    );
    expect(heard.steps).toEqual([{ action: "increment" }]);
    expect(parseNativeEvent('{"type":"accessaction","nodeId":"4","value":"up"}')).toBeNull();
    root.unmount();
  });
});

describe("what a view says to a screen reader", () => {
  const access = (props: object) => JSON.parse(viewHeadJson("7", props, false)).props.access;

  test("states, values and relations as the host takes them", () => {
    expect(
      access({
        accessibilityRole: "checkbox",
        accessibilityState: {
          checked: "mixed",
          invalid: true,
          required: true,
          orientation: "vertical",
        },
        accessibilityLabelledBy: "title",
        accessibilityDescribedBy: ["hint", "", "error"],
        accessibilityControls: ["panel"],
      }),
    ).toEqual({
      role: "checkbox",
      checked: "mixed",
      invalid: true,
      required: true,
      orientation: "vertical",
      labelledBy: ["title"],
      describedBy: ["hint", "error"],
      controls: ["panel"],
    });
    // A value's numbers that are not finite, and a state the host doesn't take, are left out.
    expect(
      access({
        accessibilityValue: { min: 0, max: Number.NaN, now: 3, text: "3 of 10" },
        accessibilityState: { pressed: true, checked: "partly" as never },
      }),
    ).toEqual({ pressed: true, value: { min: 0, now: 3, text: "3 of 10" } });
    expect(access({ accessibilityLiveRegion: "none" })).toBeUndefined();
  });

  test("the props of before are written as they were", () => {
    expect(
      viewHeadJson(
        "7",
        {
          accessibilityRole: "option",
          accessibilityLabel: "Wi-Fi",
          accessibilityState: { selected: true, checked: false },
        },
        false,
      ),
    ).toBe(
      '{"type":"view","props":{"id":"7","access":{"role":"option","label":"Wi-Fi","selected":true,"checked":false}}}',
    );
  });

  test("a view, a text and a field are named by their nativeID", async () => {
    const transport = fakeTransport();
    const root = render(
      createElement(
        View,
        { nativeID: "dialog" },
        createElement(Text, { nativeID: "title" }, "Delete?"),
        createElement(TextInput, { nativeID: "name", value: "" }),
      ),
      transport,
    );
    await nextCommit();
    transport.emit(NEW);
    const tree = JSON.parse(root.lastTree() ?? "");
    expect(tree.props.nativeId).toBe("dialog");
    expect(tree.children[0].props.nativeId).toBe("title");
    expect(tree.children[1].props.nativeId).toBe("name");
    root.unmount();
  });
});

describe("looks the host draws", () => {
  test("a view's pressed and hovered colors, after the fields of before", () => {
    expect(
      viewHeadJson(
        "7",
        {
          style: {
            backgroundColor: "#111",
            hoverBackgroundColor: "#222",
            pressedBackgroundColor: "#333",
            hoverBorderColor: "#444",
            pressedBorderColor: "#555",
          },
        },
        false,
      ),
    ).toBe(
      '{"type":"view","props":{"id":"7","background":"#111","hoverBackground":"#222","pressedBackground":"#333","hoverBorderColor":"#444","pressedBorderColor":"#555"}}',
    );
  });

  test("a text's hover color goes to a patching host, which names it", async () => {
    const transport = fakeTransport();
    const root = render(
      createElement(
        View,
        { textStyle: { hoverColor: "#00ff00" } },
        createElement(Text, { style: { color: "#888", hoverColor: "#fff" } }, "Open"),
        "loose",
      ),
      transport,
    );
    await nextCommit();
    // Before the host said it patches, texts have no id: no hover color.
    const first = JSON.parse(transport.sent[transport.sent.length - 1] ?? "");
    expect(first.children[0].props.hoverColor).toBeUndefined();
    transport.emit(NEW);
    const tree = JSON.parse(root.lastTree() ?? "");
    expect(tree.children[0].props).toMatchObject({ color: "#888", hoverColor: "#fff" });
    expect(tree.children[1].props.hoverColor).toBe("#00ff00");
    root.unmount();
  });
});
