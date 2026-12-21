/**
 * metal-ui's parts on a real host, by keyboard and pointer, under a check.
 *
 *   dashi-comp --backend winit --no-xwayland -c "bun bench/parts-check.tsx <host>"
 *
 * (with a `DASHI_COMP_SOCKET` of its own). Drives a host in check mode
 * (`MIRIN_METAL_CHECK=1`) through its simulations and checks what the app
 * hears: a menu opened from the keyboard with the keyboard on its first item,
 * the arrows skipping a disabled item, Home, typeahead, Return choosing and
 * the keyboard going back to the trigger, Escape; a dialog keeping Tab
 * inside and giving the keyboard back; a select's closed trigger stepped by
 * the arrows and opened by Space; a slider stepped by an arrow; a click
 * outside a popover closing it. Exits non-zero on any difference.
 */

import {
  type FocusChangeInfo,
  type LayoutNode,
  type NativeEvent,
  type NativeHostTransport,
  type NativeRoot,
  render,
  spawnNativeHost,
  Text,
  View,
} from "@mirinjs/metal";
import { LayerHost } from "../src/behaviors/layer-host.tsx";
import { Dialog, Menu, Popover, Select, Slider } from "../src/parts/index.ts";

const [binary] = Bun.argv.slice(2).filter((arg) => !arg.startsWith("--"));
if (!binary) {
  console.error("usage: bun bench/parts-check.tsx <host>");
  process.exit(2);
}

/** What the app heard, in order. */
const heard: string[] = [];
const focus = (name: string) => (event: FocusChangeInfo) => {
  if (event.focused) heard.push(`${name} focused`);
};
const SIZES = [
  { value: "s", label: "Small" },
  { value: "m", label: "Medium" },
  { value: "l", label: "Large" },
];
const BOX = {
  height: 28,
  paddingHorizontal: 8,
  justifyContent: "center",
  backgroundColor: "#e4e4e7",
} as const;

function App() {
  return (
    <LayerHost>
      <View style={{ flex: 1, padding: 20, gap: 12, backgroundColor: "#ffffff" }}>
        <Menu.Root
          onOpenChange={(open, { reason }) =>
            heard.push(`menu ${open ? "open" : "closed"} (${reason})`)
          }
        >
          <Menu.Trigger testID="menu-trigger" onFocusChange={focus("menu trigger")} style={BOX}>
            <Text>Fruit</Text>
          </Menu.Trigger>
          <Menu.Content style={{ padding: 4, backgroundColor: "#f4f4f5" }}>
            {["Apple", "Banana", "Cherry"].map((label) => (
              <Menu.Item
                key={label}
                value={label.toLowerCase()}
                textValue={label}
                testID={`item-${label}`}
                disabled={label === "Banana"}
                onFocusChange={focus(label)}
                onSelect={() => heard.push(`chose ${label}`)}
                style={({ highlighted }) => ({
                  ...BOX,
                  backgroundColor: highlighted ? "#bfdbfe" : "#f4f4f5",
                })}
              >
                <Text>{label}</Text>
              </Menu.Item>
            ))}
          </Menu.Content>
        </Menu.Root>

        <Dialog.Root
          onOpenChange={(open, { reason }) =>
            heard.push(`dialog ${open ? "open" : "closed"} (${reason})`)
          }
        >
          <Dialog.Trigger
            testID="dialog-trigger"
            onFocusChange={focus("dialog trigger")}
            style={BOX}
          >
            <Text>Delete…</Text>
          </Dialog.Trigger>
          <Dialog.Content style={{ width: 260, padding: 16, gap: 8, backgroundColor: "#ffffff" }}>
            <Dialog.Title>
              <Text>Delete 3 files?</Text>
            </Dialog.Title>
            <Dialog.Close testID="cancel" onFocusChange={focus("cancel")} style={BOX}>
              <Text>Cancel</Text>
            </Dialog.Close>
            <Dialog.Close testID="delete" onFocusChange={focus("delete")} style={BOX}>
              <Text>Delete</Text>
            </Dialog.Close>
          </Dialog.Content>
        </Dialog.Root>

        <Select.Root
          defaultValue="m"
          items={SIZES}
          onValueChange={(value) => heard.push(`size ${value}`)}
        >
          <Select.Trigger testID="select-trigger" style={{ ...BOX, width: 120 }}>
            <Select.Value />
          </Select.Trigger>
          <Select.Content style={{ padding: 4, backgroundColor: "#f4f4f5" }}>
            {SIZES.map((size) => (
              <Select.Item
                key={size.value}
                value={size.value}
                textValue={size.label}
                onFocusChange={focus(size.label)}
                style={BOX}
              >
                <Text>{size.label}</Text>
              </Select.Item>
            ))}
          </Select.Content>
        </Select.Root>

        <Slider.Root
          testID="slider"
          max={10}
          onValueCommit={(value) => heard.push(`slider ${value}`)}
          style={{ width: 200, height: 20 }}
        >
          <Slider.Track style={{ height: 4, backgroundColor: "#d4d4d8" }} />
        </Slider.Root>

        <Popover.Root
          onOpenChange={(open, { reason }) =>
            heard.push(`popover ${open ? "open" : "closed"} (${reason})`)
          }
        >
          <Popover.Trigger testID="popover-trigger" style={BOX}>
            <Text>Share</Text>
          </Popover.Trigger>
          <Popover.Content style={{ padding: 8, backgroundColor: "#f4f4f5" }}>
            <Text>Link copied</Text>
          </Popover.Content>
        </Popover.Root>
      </View>
    </LayerHost>
  );
}

const failures: string[] = [];
function expect(what: string, got: unknown, want: unknown): void {
  const [a, b] = [JSON.stringify(got), JSON.stringify(want)];
  if (a !== b) failures.push(`${what}:\n    got  ${a}\n    want ${b}`);
  else console.log(`ok   ${what}`);
}

const settles: Array<(scene: string) => void> = [];
const layouts: Array<(nodes: LayoutNode[]) => void> = [];
const transport: NativeHostTransport = spawnNativeHost(binary, {
  title: "parts check",
  width: 640,
  height: 480,
  env: { MIRIN_METAL_CHECK: "1" },
});
const protocol: { says: Extract<NativeEvent, { type: "protocol" }> | null } = { says: null };
transport.onEvent((event) => {
  if (event.type === "protocol") protocol.says = event;
  if (event.type === "settled") settles.shift()?.(event.scene ?? "");
  if (event.type === "layout") layouts.shift()?.(event.nodes);
});
const root: NativeRoot = render(<App />, transport);

/** Settle until a round brings nothing new. */
async function settled(): Promise<void> {
  for (let round = 0; round < 3; round += 1) {
    let waiter: (scene: string) => void = () => {};
    const answer = new Promise<string>((resolve) => {
      waiter = resolve;
      settles.push(resolve);
    });
    transport.simulate({ kind: "settle" });
    const answered = await Promise.race([
      answer.then(() => true),
      Bun.sleep(30_000).then(() => false),
    ]);
    // Timed out: drop the waiter, or the next answer would go to it.
    if (!answered) settles.splice(settles.indexOf(waiter), 1);
    await Bun.sleep(0);
  }
}
const id = (testID: string): string => root.nodeId(testID) ?? `missing ${testID}`;
const take = (): string[] => heard.splice(0);
async function key(keystroke: string): Promise<void> {
  transport.simulate({ kind: "key", keystroke });
  await settled();
}

await settled();
const { says } = protocol;
if (!says?.focusCommands || !says.focusEvents || !says.groupEnds) {
  console.error("parts-check: the host lacks focusCommands, focusEvents or groupEnds");
  process.exit(1);
}
take();

// A menu, from the keyboard.
transport.simulate({ kind: "focus", id: id("menu-trigger") });
await settled();
take();
await key("space");
expect("Space opens the menu on its first item", take(), ["menu open (press)", "Apple focused"]);
await key("down");
expect("Down skips the disabled item", take(), ["Cherry focused"]);
await key("home");
expect("Home goes to the first item", take(), ["Apple focused"]);
await key("c");
expect("typing jumps to an item", take(), ["Cherry focused"]);
await key("enter");
expect("Return chooses it; the keyboard goes back", take(), [
  "chose Cherry",
  "menu closed (select)",
  "menu trigger focused",
]);
await key("space");
take();
await key("escape");
expect("Escape closes it; the keyboard goes back", take(), [
  "menu closed (escape)",
  "menu trigger focused",
]);

// A dialog keeps Tab inside.
transport.simulate({ kind: "focus", id: id("dialog-trigger") });
await settled();
take();
await key("space");
expect("Space opens the dialog", take(), ["dialog open (press)"]);
await key("tab");
await key("tab");
await key("tab");
const inside = take().filter((line) => line.endsWith("focused"));
expect(
  "Tab stays inside the dialog",
  inside.every((line) => line === "cancel focused" || line === "delete focused") &&
    inside.length === 3,
  true,
);
await key("escape");
expect("Escape closes the dialog; the keyboard goes back", take(), [
  "dialog closed (escape)",
  "dialog trigger focused",
]);

// A select's closed trigger: the arrows step it, Space opens it on the chosen option.
transport.simulate({ kind: "focus", id: id("select-keys:1") });
await settled();
take();
await key("down");
expect("Down steps the closed select", take(), ["size l"]);
await key("space");
expect("Space opens it on the chosen option", take(), ["Large focused"]);
// The keyboard goes back to the stop it opened from (a host logs a focus() it can't place).
await key("escape");
take();

// A slider: an arrow steps it and commits.
transport.simulate({ kind: "focus", id: id("slider-keys:0") });
await settled();
take();
await key("right");
expect("Right steps the slider", take(), ["slider 1"]);

// A popover: a click opens it, a click outside closes it.
transport.simulate({ kind: "click", id: id("popover-trigger") });
await settled();
const layout = await new Promise<LayoutNode[]>((resolve) => {
  layouts.push(resolve);
  transport.simulate({ kind: "layout" });
});
const window = layout.reduce(
  (size, node) => ({
    w: Math.max(size.w, node.x + node.width),
    h: Math.max(size.h, node.y + node.height),
  }),
  { w: 0, h: 0 },
);
// A real press, through GPUI's hit test: the layer's backdrop is on top there.
transport.simulate({ kind: "down", x: window.w - 10, y: window.h - 10 });
await settled();
transport.simulate({ kind: "up" });
await settled();
expect("a click outside closes the popover", take(), [
  "popover open (press)",
  "popover closed (outside-press)",
]);

root.unmount();
transport.close();
if (failures.length > 0) {
  console.error(`\nparts-check: ${failures.length} failed\n  ${failures.join("\n  ")}`);
  process.exit(1);
}
console.log("parts-check: all passed");
process.exit(0);
