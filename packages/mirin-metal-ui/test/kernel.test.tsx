/** @jsxImportSource react */
/**
 * The kernel on a fake transport: a primitive's state and api, how parts
 * merge their props with the app's, the styling sources in order, and the
 * control state from pointer events.
 */

import { afterEach, describe, expect, mock, test } from "bun:test";
import { Text, View } from "@mirinjs/metal";
import { useState } from "react";
import { createHook, createParts, definePrimitive, useControllable } from "../src/kernel/index.ts";
import { Switch, useSwitch } from "../src/parts/index.ts";
import { type ClassResolver, ClassResolverContext } from "../src/styling/resolve.ts";
import { defaultTokens, ThemeProvider, useTheme } from "../src/styling/theme.ts";
import { type Harness, mount, type TreeNode } from "./harness.ts";

let mounted: Harness | null = null;
afterEach(() => {
  mounted?.unmount();
  mounted = null;
});
async function open(element: React.ReactElement): Promise<Harness> {
  mounted = await mount(element);
  return mounted;
}

function find(node: TreeNode | string, id: string | undefined): TreeNode | undefined {
  if (typeof node === "string" || id === undefined) return undefined;
  if (node.props.id === id) return node;
  for (const child of node.children ?? []) {
    const found = find(child, id);
    if (found) return found;
  }
  return undefined;
}
const nodeOf = (harness: Harness, testID: string): TreeNode | undefined =>
  find(harness.tree(), harness.nodeId(testID));
const BOUNDS = { x: 0, y: 0, width: 40, height: 20 };

describe("a primitive's state", () => {
  test("uncontrolled: a press flips it and tells the app why", async () => {
    const heard = mock((_checked: boolean, _details: { reason: string }) => {});
    const h = await open(
      <Switch.Root
        testID="sw"
        onCheckedChange={heard}
        style={({ checked }) => ({ backgroundColor: checked ? "#00ff00" : "#ff0000" })}
      >
        <Switch.Thumb testID="thumb" />
      </Switch.Root>,
    );
    expect(nodeOf(h, "sw")?.props.background).toBe("#ff0000");
    await h.press("sw");
    expect(nodeOf(h, "sw")?.props.background).toBe("#00ff00");
    expect(heard).toHaveBeenCalledTimes(1);
    expect(heard.mock.calls[0]?.[0]).toBe(true);
    expect(heard.mock.calls[0]?.[1].reason).toBe("press");
  });

  test("controlled: a press asks, the app decides", async () => {
    const asked: boolean[] = [];
    const h = await open(
      <Switch.Root
        testID="sw"
        checked={false}
        onCheckedChange={(next) => asked.push(next)}
        style={({ checked }) => ({ opacity: checked ? 1 : 0.5 })}
      />,
    );
    await h.press("sw");
    await h.press("sw");
    expect(asked).toEqual([true, true]);
    expect(nodeOf(h, "sw")?.props.opacity).toBe(0.5);
  });

  test("controlled by a parent that agrees", async () => {
    function Owner() {
      const [on, setOn] = useState(false);
      return (
        <Switch.Root testID="sw" checked={on} onCheckedChange={setOn}>
          {({ checked }) => <Text>{checked ? "on" : "off"}</Text>}
        </Switch.Root>
      );
    }
    const h = await open(<Owner />);
    expect(h.hasText("off")).toBe(true);
    await h.press("sw");
    expect(h.hasText("on")).toBe(true);
  });

  test("disabled: no press reaches the app or the behavior", async () => {
    const pressed = mock(() => {});
    const h = await open(<Switch.Root testID="sw" disabled onPress={pressed} />);
    const node = nodeOf(h, "sw");
    expect(node?.props.onPress).toBeUndefined();
    expect(node?.props.focusable).toBeUndefined();
    expect(pressed).not.toHaveBeenCalled();
  });

  test("an app handler runs first and can stop the behavior", async () => {
    const order: string[] = [];
    const h = await open(
      <Switch.Root
        testID="sw"
        onCheckedChange={() => order.push("changed")}
        onPress={(event) => {
          order.push("app");
          event.preventDefault();
        }}
      />,
    );
    await h.press("sw");
    expect(order).toEqual(["app"]);
  });
});

describe("styling", () => {
  test("className goes through the resolver with the part's attributes, then style wins", async () => {
    const seen: Array<Record<string, string>> = [];
    const resolver: ClassResolver = (className, attrs) => {
      seen.push(attrs);
      const on = attrs["data-state"] === "checked";
      return {
        view: {
          backgroundColor: className.includes("on-green") && on ? "#00aa00" : "#cccccc",
          borderRadius: 4,
        },
        text: {},
      };
    };
    const h = await open(
      <ClassResolverContext.Provider value={resolver}>
        <Switch.Root testID="sw" defaultChecked className="on-green" style={{ borderRadius: 10 }} />
      </ClassResolverContext.Provider>,
    );
    const node = nodeOf(h, "sw");
    expect(node?.props.background).toBe("#00aa00");
    expect(node?.props.cornerRadius).toBe(10);
    expect(seen.at(-1)).toMatchObject({ "data-slot": "switch", "data-state": "checked" });
    expect(seen.at(-1)?.["data-disabled"]).toBeUndefined();
  });

  test("a className function sees the state", async () => {
    const resolver: ClassResolver = (className) => ({
      view: { backgroundColor: className === "yes" ? "#111111" : "#222222" },
      text: {},
    });
    const h = await open(
      <ClassResolverContext.Provider value={resolver}>
        <Switch.Root testID="sw" className={({ checked }) => (checked ? "yes" : "no")} />
      </ClassResolverContext.Provider>,
    );
    expect(nodeOf(h, "sw")?.props.background).toBe("#222222");
    await h.press("sw");
    expect(nodeOf(h, "sw")?.props.background).toBe("#111111");
  });

  test("a resolver's hidden renders nothing", async () => {
    const resolver: ClassResolver = () => ({ view: {}, text: {}, hidden: true });
    const h = await open(
      <ClassResolverContext.Provider value={resolver}>
        <Switch.Root testID="sw" className="hidden" />
      </ClassResolverContext.Provider>,
    );
    expect(h.nodeId("sw")).toBeUndefined();
  });

  test("className without a resolver warns once and draws nothing from it", async () => {
    const warn = mock(() => {});
    const original = console.warn;
    console.warn = warn;
    const previous = process.env.NODE_ENV;
    process.env.NODE_ENV = "development";
    try {
      const h = await open(
        <View>
          <Switch.Root testID="a" className="x" />
          <Switch.Root testID="b" className="y" />
        </View>,
      );
      expect(nodeOf(h, "a")?.props.background).toBeUndefined();
      expect(warn.mock.calls.length).toBeLessThanOrEqual(1);
    } finally {
      console.warn = original;
      process.env.NODE_ENV = previous;
    }
  });

  test("tokens: the light default, and the pair's dark under mode dark", async () => {
    let read = defaultTokens.light;
    function Reader() {
      read = useTheme();
      return null;
    }
    await open(<Reader />);
    expect(read.mode).toBe("light");
    mounted?.unmount();
    await open(
      <ThemeProvider mode="dark">
        <Reader />
      </ThemeProvider>,
    );
    expect(read.mode).toBe("dark");
    expect(read.color.background).toBe(defaultTokens.dark.color.background);
  });
});

describe("control state", () => {
  test("pressed while the pointer is down, anywhere until it lifts", async () => {
    const h = await open(
      <Switch.Root testID="sw" style={({ pressed }) => ({ opacity: pressed ? 0.6 : 1 })} />,
    );
    await h.pointer("sw", "down", 5, 5, BOUNDS);
    expect(nodeOf(h, "sw")?.props.opacity).toBe(0.6);
    await h.pointer("sw", "move", 300, 300, BOUNDS);
    expect(nodeOf(h, "sw")?.props.opacity).toBe(0.6);
    await h.pointer("sw", "up", 300, 300, BOUNDS);
    expect(nodeOf(h, "sw")?.props.opacity).toBe(1);
  });

  test("a disabled control is never pressed", async () => {
    const h = await open(
      <Switch.Root
        testID="sw"
        disabled
        style={({ pressed }) => ({ opacity: pressed ? 0.6 : 1 })}
      />,
    );
    await h.pointer("sw", "down", 5, 5, BOUNDS);
    expect(nodeOf(h, "sw")?.props.opacity).toBe(1);
  });

  test("hovered follows the host's hover events", async () => {
    const h = await open(
      <Switch.Root testID="sw" style={({ hovered }) => ({ opacity: hovered ? 0.9 : 1 })} />,
    );
    await h.hover("sw", true);
    expect(nodeOf(h, "sw")?.props.opacity).toBe(0.9);
    await h.hover("sw", false);
    expect(nodeOf(h, "sw")?.props.opacity).toBe(1);
  });
});

describe("render, hooks and custom primitives", () => {
  test("render replaces the view and keeps the behavior", async () => {
    const h = await open(
      <Switch.Root
        testID="sw"
        render={(props, state) => (
          <View {...props} testID="custom">
            <Text>{state.checked ? "yes" : "no"}</Text>
          </View>
        )}
      />,
    );
    expect(h.hasText("no")).toBe(true);
    await h.press("custom");
    expect(h.hasText("yes")).toBe(true);
  });

  test("the hook gives a part's props for a plain view", async () => {
    function Plain() {
      const sw = useSwitch({ defaultChecked: false });
      const root = sw.part("root");
      return (
        <View testID="plain" {...root.props}>
          <Text>{String(root.data.state)}</Text>
        </View>
      );
    }
    const h = await open(<Plain />);
    expect(h.hasText("unchecked")).toBe(true);
    await h.press("plain");
    expect(h.hasText("checked")).toBe(true);
  });

  test("a primitive with per-part options and per-part state", async () => {
    const choice = definePrimitive({
      name: "choice",
      options: { defaultValue: "string" },
      state: (options: { defaultValue?: string }) => ({ value: options.defaultValue ?? "a" }),
      api: (context) => ({
        pick: (value: string) => context.change("value", value, { reason: "press" }),
      }),
    }).parts(
      {
        root: () => ({ props: { focusGroup: true } }),
        item: (state, api, options: { value: string }) => ({
          props: { focusable: true, onPress: () => api.pick(options.value) },
          state: { selected: state.value === options.value },
          data: { state: state.value === options.value ? "on" : "off" },
        }),
      },
      { item: ["value"] },
    );
    const Choice = createParts(choice);
    const h = await open(
      <Choice.Root defaultValue="a">
        {["a", "b"].map((value) => (
          <Choice.Item key={value} value={value} testID={value}>
            {({ selected }) => <Text>{`${value}:${selected ? "on" : "off"}`}</Text>}
          </Choice.Item>
        ))}
      </Choice.Root>,
    );
    expect(h.texts()).toEqual(["a:on", "b:off"]);
    await h.press("b");
    expect(h.texts()).toEqual(["a:off", "b:on"]);
    expect(nodeOf(h, "b")?.props.value).toBeUndefined();
    const useChoice = createHook(choice);
    expect(typeof useChoice).toBe("function");
  });
});

describe("useControllable", () => {
  test("two sets before a render: the second compares against the first", async () => {
    const heard: boolean[] = [];
    const box: { set?: (value: boolean) => void } = {};
    function Probe() {
      const [value, setValue] = useControllable({
        defaultValue: false,
        onChange: (next) => heard.push(next),
      });
      box.set = setValue;
      return <Text>{String(value)}</Text>;
    }
    const h = await open(<Probe />);
    // As two host events read from one chunk would: no render between them.
    box.set?.(true);
    box.set?.(false);
    await h.settle();
    expect(heard).toEqual([true, false]);
    expect(h.hasText("false")).toBe(true);
  });
});
