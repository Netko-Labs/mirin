/** @jsxImportSource react */
/**
 * Layers and popups on a fake transport: placement, typeahead, and the
 * open, dismiss and choose paths of Popover, Menu, ContextMenu, Tooltip and
 * Dialog. Keyboard focus moved by the driver needs a host with `focusCall`;
 * those paths are checked against a real host.
 */

import { afterEach, describe, expect, mock, test } from "bun:test";
import { Text } from "@mirinjs/metal";
import { LayerHost } from "../src/behaviors/layer-host.tsx";
import { place } from "../src/behaviors/position.ts";
import { match, typed } from "../src/behaviors/typeahead.ts";
import { ContextMenu, Dialog, Menu, Popover, Tooltip } from "../src/parts/index.ts";
import { type Harness, mount, type TreeNode } from "./harness.ts";

let mounted: Harness | null = null;
afterEach(() => {
  mounted?.unmount();
  mounted = null;
});
async function open(element: React.ReactElement): Promise<Harness> {
  mounted = await mount(<LayerHost>{element}</LayerHost>);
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
const nodeOf = (h: Harness, testID: string): TreeNode | undefined =>
  find(h.tree(), h.nodeId(testID));

describe("place", () => {
  const room = { width: 400, height: 300 };
  const size = { width: 100, height: 80 };
  test("below the anchor, at its start, by default", () => {
    expect(place({ anchor: { x: 20, y: 20, width: 60, height: 20 }, size, room })).toEqual({
      x: 20,
      y: 44,
      side: "bottom",
      align: "start",
    });
  });
  test("flips above when there is no room below", () => {
    const placed = place({ anchor: { x: 20, y: 250, width: 60, height: 20 }, size, room });
    expect(placed.side).toBe("top");
    expect(placed.y).toBe(250 - 4 - 80);
  });
  test("clamps inside the window when it fits on neither side", () => {
    const placed = place({
      anchor: { x: 380, y: 100, width: 10, height: 10 },
      size: { width: 100, height: 250 },
      room,
    });
    expect(placed.x).toBe(400 - 6 - 100);
    // Below, slid up as far as it must: as close to the anchor as it can stay.
    expect(placed.y).toBe(300 - 6 - 250);
  });
  test("centre and end alignment; the right side", () => {
    const anchor = { x: 100, y: 100, width: 60, height: 20 };
    expect(place({ anchor, size, room, align: "center" }).x).toBe(80);
    expect(place({ anchor, size, room, align: "end" }).x).toBe(60);
    const right = place({ anchor, size, room, side: "right", align: "start" });
    expect([right.x, right.y, right.side]).toEqual([164, 100, "right"]);
  });
  test("an unknown window keeps the asked place", () => {
    expect(
      place({ anchor: { x: 5, y: 5, width: 10, height: 10 }, size, room: { width: 0, height: 0 } })
        .y,
    ).toBe(19);
  });
});

describe("typeahead", () => {
  const items = [
    { key: "apple", label: "Apple" },
    { key: "apricot", label: "Apricot" },
    { key: "banana", label: "Banana", disabled: true },
    { key: "blueberry", label: "Blueberry" },
  ];
  test("a letter moves to the next item starting with it, and cycles", () => {
    expect(match(items, "a", null)).toBe("apple");
    expect(match(items, "a", "apple")).toBe("apricot");
    expect(match(items, "aa", "apricot")).toBe("apple");
  });
  test("a longer query matches the current item itself; disabled items are skipped", () => {
    expect(match(items, "apr", "apricot")).toBe("apricot");
    expect(match(items, "b", null)).toBe("blueberry");
    expect(match(items, "z", null)).toBeNull();
  });
  test("a pause starts a new word", () => {
    const first = typed({ text: "", at: 0 }, "A", 1000);
    expect(typed(first, "p", 1100).text).toBe("ap");
    expect(typed(first, "p", 5000).text).toBe("p");
  });
});

describe("Popover", () => {
  function Example({
    onOpenChange,
  }: {
    onOpenChange?: (open: boolean, details: { reason: string }) => void;
  }) {
    return (
      <Popover.Root onOpenChange={onOpenChange}>
        <Popover.Trigger testID="trigger">
          <Text>Share</Text>
        </Popover.Trigger>
        <Popover.Content testID="content">
          <Text>Link copied</Text>
          <Popover.Close testID="close">
            <Text>Done</Text>
          </Popover.Close>
        </Popover.Content>
      </Popover.Root>
    );
  }

  test("opens on press, into the layer, placed under the trigger once measured", async () => {
    const h = await open(<Example />);
    expect(h.hasText("Link copied")).toBe(false);
    await h.press("trigger");
    expect(h.hasText("Link copied")).toBe(true);
    const content = nodeOf(h, "content");
    expect(content?.props.occlude).toBe(true);
    expect(content?.props.opacity).toBeUndefined();
  });

  test("closes on Escape, on a press outside, and from Close, saying why", async () => {
    const reasons: string[] = [];
    const h = await open(
      <Example onOpenChange={(isOpen, details) => reasons.push(`${isOpen}:${details.reason}`)} />,
    );
    await h.press("trigger");
    await h.windowKey("escape");
    expect(h.hasText("Link copied")).toBe(false);
    await h.press("trigger");
    await h.press("layer-backdrop");
    expect(h.hasText("Link copied")).toBe(false);
    await h.press("trigger");
    await h.press("close");
    expect(h.hasText("Link copied")).toBe(false);
    expect(reasons).toEqual([
      "true:press",
      "false:escape",
      "true:press",
      "false:outside-press",
      "true:press",
      "false:close",
    ]);
  });

  test("other window keys don't close it", async () => {
    const h = await open(<Example />);
    await h.press("trigger");
    await h.windowKey("a", { text: "a" });
    expect(h.hasText("Link copied")).toBe(true);
  });
});

describe("Menu", () => {
  function Example({ onSelect }: { onSelect: (value: string) => void }) {
    return (
      <Menu.Root>
        <Menu.Trigger testID="trigger">
          <Text>Fruit</Text>
        </Menu.Trigger>
        <Menu.Content testID="content">
          {["Apple", "Banana", "Cherry"].map((label) => (
            <Menu.Item
              key={label}
              value={label.toLowerCase()}
              textValue={label}
              testID={label}
              onSelect={() => onSelect(label)}
              disabled={label === "Banana"}
            >
              {({ highlighted }) => <Text>{`${label}${highlighted ? " *" : ""}`}</Text>}
            </Menu.Item>
          ))}
          <Menu.Separator testID="sep" />
        </Menu.Content>
      </Menu.Root>
    );
  }

  test("opens with its first item highlighted, a menu of menu items", async () => {
    const h = await open(<Example onSelect={() => {}} />);
    await h.press("trigger");
    expect(h.hasText("Apple *")).toBe(true);
    expect(nodeOf(h, "content")?.props.focusGroup).toBe(true);
    expect(nodeOf(h, "Banana")?.props.focusable).toBeUndefined();
  });

  test("typing jumps to an item, skipping disabled ones", async () => {
    const h = await open(<Example onSelect={() => {}} />);
    await h.press("trigger");
    await h.windowKey("c", { text: "c" });
    expect(h.hasText("Cherry *")).toBe(true);
    await h.windowKey("b", { text: "b" });
    expect(h.hasText("Cherry *")).toBe(true);
  });

  test("hover highlights; choosing an item selects it and closes the menu", async () => {
    const chosen = mock((_value: string) => {});
    const h = await open(<Example onSelect={chosen} />);
    await h.press("trigger");
    await h.hover("Cherry", true);
    expect(h.hasText("Cherry *")).toBe(true);
    await h.press("Cherry");
    expect(chosen).toHaveBeenCalledWith("Cherry");
    expect(h.hasText("Cherry")).toBe(false);
  });

  test("a disabled item can't be chosen", async () => {
    const chosen = mock((_value: string) => {});
    const h = await open(<Example onSelect={chosen} />);
    await h.press("trigger");
    await h.press("Banana");
    expect(chosen).not.toHaveBeenCalled();
    expect(h.hasText("Banana")).toBe(true);
  });
});

describe("ContextMenu", () => {
  test("opens at the pointer on a right-click", async () => {
    const h = await open(
      <ContextMenu.Root>
        <ContextMenu.Trigger testID="area" style={{ width: 300, height: 200 }}>
          <Text>Files</Text>
        </ContextMenu.Trigger>
        <ContextMenu.Content testID="content">
          <ContextMenu.Item value="rename">
            <Text>Rename</Text>
          </ContextMenu.Item>
        </ContextMenu.Content>
      </ContextMenu.Root>,
    );
    await h.layout("window-layer", { x: 0, y: 0, width: 800, height: 600 });
    await h.contextMenu("area", 120, 60);
    expect(h.hasText("Rename")).toBe(true);
    const content = nodeOf(h, "content");
    expect(content?.props.left).toBe(120);
    expect(content?.props.top).toBe(60);
  });
});

describe("Tooltip", () => {
  test("shows after the pointer rests, hides when it leaves", async () => {
    const h = await open(
      <Tooltip.Root delay={200}>
        <Tooltip.Trigger testID="trigger">
          <Text>Save</Text>
        </Tooltip.Trigger>
        <Tooltip.Content testID="tip">
          <Text>Save the file (⌃S)</Text>
        </Tooltip.Content>
      </Tooltip.Root>,
    );
    await h.hover("trigger", true);
    expect(h.hasText("Save the file")).toBe(false);
    await Bun.sleep(250);
    await h.settle();
    expect(h.hasText("Save the file")).toBe(true);
    expect(nodeOf(h, "tip")?.props.occlude).toBeUndefined();
    await h.hover("trigger", false);
    expect(h.hasText("Save the file")).toBe(false);
  });
});

describe("Dialog", () => {
  function Example({ dismissOnOutsidePress }: { dismissOnOutsidePress?: boolean }) {
    return (
      <Dialog.Root>
        <Dialog.Trigger testID="trigger">
          <Text>Delete…</Text>
        </Dialog.Trigger>
        <Dialog.Content
          testID="content"
          backdropColor="#00000066"
          dismissOnOutsidePress={dismissOnOutsidePress}
        >
          <Dialog.Title>
            <Text>Delete 3 files?</Text>
          </Dialog.Title>
          <Dialog.Close testID="cancel">
            <Text>Cancel</Text>
          </Dialog.Close>
        </Dialog.Content>
      </Dialog.Root>
    );
  }

  test("modal: traps Tab, washes the app, closes from Close", async () => {
    const h = await open(<Example />);
    await h.press("trigger");
    expect(nodeOf(h, "content")?.props.focusTrap).toBe(true);
    expect(nodeOf(h, "layer-backdrop")?.props.background).toBe("#00000066");
    await h.press("cancel");
    expect(h.hasText("Delete 3 files?")).toBe(false);
  });

  test("an alert dialog ignores a press outside but not Escape", async () => {
    const h = await open(<Example dismissOnOutsidePress={false} />);
    await h.press("trigger");
    await h.press("layer-backdrop");
    expect(h.hasText("Delete 3 files?")).toBe(true);
    await h.windowKey("escape");
    expect(h.hasText("Delete 3 files?")).toBe(false);
  });
});
