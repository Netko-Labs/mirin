/**
 * `<Embed>`: another process's frames in a box (Dashi's browser shows its
 * pages this way). The host keeps the connection by the node's id, so the id
 * must stay the same while the element is mounted.
 */

import { describe, expect, test } from "bun:test";
import { createElement, useState } from "react";
import { Embed, Text, View } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { render } from "../src/render.ts";
import type { NativeEvent, NativeTransport } from "../src/types.ts";

interface FakeTransport extends NativeTransport {
  sent: string[];
}

function fakeTransport(): FakeTransport {
  return {
    sent: [],
    send(treeJson) {
      this.sent.push(treeJson);
    },
    onEvent(_listener: (event: NativeEvent) => void) {},
    onClose() {},
    simulate() {},
    close() {},
  };
}

const nextCommit = () => Bun.sleep(25);

type Node = { type: string; props: Record<string, unknown>; children?: Node[] };

function lastTree(transport: FakeTransport): Node {
  return JSON.parse(transport.sent.at(-1) ?? "");
}

function findEmbed(node: Node): Node | undefined {
  if (node.type === "embed") return node;
  for (const child of node.children ?? []) {
    const found = findEmbed(child);
    if (found) return found;
  }
  return undefined;
}

describe("embed", () => {
  test("is the host's embed node, named, with its box", async () => {
    const transport = fakeTransport();
    const root = render(
      createElement(
        View,
        null,
        createElement(Embed, {
          socket: "/run/user/1000/page.sock",
          style: { flex: 1, borderRadius: 10, opacity: 0.9 },
        }),
      ),
      transport,
    );
    await nextCommit();
    const embed = findEmbed(lastTree(transport));
    expect(embed).toBeDefined();
    const { id, ...rest } = embed?.props ?? {};
    expect(typeof id).toBe("string");
    expect(rest).toEqual({
      socket: "/run/user/1000/page.sock",
      fill: true,
      cornerRadius: 10,
      opacity: 0.9,
    });
    expect(embed?.children).toBeUndefined();
    root.unmount();
  });

  test("keeps its id while mounted, so the host keeps the connection", async () => {
    const transport = fakeTransport();
    let setTitle: (title: string) => void = () => {};
    function Page() {
      const [title, set] = useState("one");
      setTitle = set;
      return createElement(
        View,
        null,
        createElement(Text, null, title),
        createElement(Embed, { socket: "/tmp/a.sock", style: { width: 640, height: 480 } }),
      );
    }
    const root = render(createElement(Page), transport);
    await nextCommit();
    const first = findEmbed(lastTree(transport))?.props.id;
    setTitle("two");
    await nextCommit();
    const second = findEmbed(lastTree(transport))?.props;
    expect(second?.id).toBe(first);
    expect(second?.width).toBe(640);
    expect(second?.height).toBe(480);
    root.unmount();
  });

  test("passes its shortcuts to the host, and leaves an empty list out", async () => {
    const transport = fakeTransport();
    let setKeys: (keys: string[]) => void = () => {};
    function Page() {
      const [keys, set] = useState(["ctrl+l", "ctrl+shift+tab"]);
      setKeys = set;
      return createElement(Embed, { socket: "/tmp/a.sock", passKeys: keys });
    }
    const root = render(createElement(Page), transport);
    await nextCommit();
    expect(findEmbed(lastTree(transport))?.props.passKeys).toEqual(["ctrl+l", "ctrl+shift+tab"]);
    setKeys([]);
    await nextCommit();
    expect(findEmbed(lastTree(transport))?.props.passKeys).toBeUndefined();
    root.unmount();
  });

  test("the host's word is parsed", () => {
    const line = '{"type":"protocol","nodeId":"root","patches":1,"embed":true,"embedKeys":true}';
    expect(parseNativeEvent(line)).toEqual({
      type: "protocol",
      nodeId: "root",
      patches: 1,
      embed: true,
      embedKeys: true,
    });
  });
});
