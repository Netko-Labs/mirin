/**
 * The keyboard and the pointer's looks, in a real window under a check.
 *
 *   bun bench/focus-check.tsx <host>
 *
 * Drives a host in check mode (`MIRIN_METAL_CHECK=1`) through its
 * simulations and checks what the app hears:
 *
 * - `focus()` and `blur()` on a view's and a field's `ref` move the
 *   keyboard, and `onFocusChange` hears it, with whether the ring shows;
 * - Home and End move to a `focusGroup`'s ends and, with `selectsOnFocus`,
 *   press what they reach;
 * - Escape in a field reaches its `onKeyPress`, and on a focused view the
 *   last `onWindowKeyDown` view;
 * - a screen reader's `increment` reaches `onAccessibilityAction`;
 * - a card's `pressedBackgroundColor`, `hoverBorderColor` and a text's
 *   `hoverColor` show and go as the pointer moves, goes down and comes up
 *   (the frame each step settles into, by its digest), and a host that
 *   keeps subtrees draws the same frames as one that draws them whole
 *   (`MIRIN_METAL_RETAIN=0`).
 *
 * Exits non-zero on any difference. Needs a Wayland compositor that
 * presents: `dashi-comp --backend winit --no-xwayland -c "bun
 * bench/focus-check.tsx <host>"` with a `DASHI_COMP_SOCKET` of its own.
 */

import { createRef, useState } from "react";
import {
  type AccessibilityActionInfo,
  type FocusChangeInfo,
  type LayoutNode,
  type NativeEvent,
  type NativeHostTransport,
  type NativeRoot,
  render,
  spawnNativeHost,
  Text,
  TextInput,
  type TextInputHandle,
  View,
  type ViewHandle,
  type WindowKeyInfo,
} from "../src/index.ts";

const [binary] = Bun.argv.slice(2).filter((arg) => !arg.startsWith("--"));
if (!binary) {
  console.error("usage: bun bench/focus-check.tsx <host>");
  process.exit(2);
}

/** What the app heard, in order. */
const heard: string[] = [];
const tabs = ["a", "b", "c"] as const;

const field = createRef<TextInputHandle>();
const tabRefs = Object.fromEntries(tabs.map((tab) => [tab, createRef<ViewHandle>()])) as Record<
  (typeof tabs)[number],
  ReturnType<typeof createRef<ViewHandle>>
>;

const said = (name: string) => (event: FocusChangeInfo) =>
  heard.push(`${name} ${event.focused ? "focused" : "blurred"}${event.visible ? " ring" : ""}`);

function App() {
  const [value, setValue] = useState(4);
  return (
    <View
      style={{ flex: 1, padding: 20, gap: 12, backgroundColor: "#18181b" }}
      onWindowKeyDown={(event: WindowKeyInfo) => heard.push(`window ${event.key}`)}
    >
      <TextInput
        ref={field}
        testID="field"
        value=""
        onFocusChange={said("field")}
        onKeyPress={(key) => heard.push(`field ${key}`)}
        style={{ width: 200, color: "#ffffff" }}
      />
      <View focusGroup selectsOnFocus style={{ flexDirection: "row", gap: 8 }}>
        {tabs.map((tab) => (
          <View
            key={tab}
            ref={tabRefs[tab]}
            testID={tab}
            focusable
            accessibilityRole="tab"
            accessibilityLabel={tab}
            onPress={() => heard.push(`press ${tab}`)}
            onFocusChange={said(tab)}
            style={{ width: 60, height: 30, backgroundColor: "#3f3f46" }}
          />
        ))}
      </View>
      <View
        testID="card"
        onPress={() => heard.push("press card")}
        style={{
          width: 200,
          height: 60,
          padding: 8,
          backgroundColor: "#202020",
          borderWidth: 1,
          borderColor: "#404040",
          pressedBackgroundColor: "#7f1d1d",
          hoverBorderColor: "#3b82f6",
          pressedBorderColor: "#facc15",
        }}
      >
        <View testID="head" style={{ flexDirection: "row" }}>
          <Text style={{ color: "#a1a1aa", hoverColor: "#22c55e" }}>Open</Text>
        </View>
        <Text style={{ color: "#a1a1aa" }}>plain</Text>
      </View>
      <View
        testID="slider"
        focusable
        accessibilityRole="slider"
        accessibilityLabel="Volume"
        accessibilityValue={{ min: 0, max: 10, now: value }}
        onAccessibilityAction={(event: AccessibilityActionInfo) => {
          heard.push(`slider ${event.action}`);
          setValue((now) => now + (event.action === "increment" ? 1 : -1));
        }}
        style={{ width: 120, height: 12, backgroundColor: "#52525b" }}
      />
    </View>
  );
}

const failures: string[] = [];
function expect(what: string, got: unknown, want: unknown): void {
  const [a, b] = [JSON.stringify(got), JSON.stringify(want)];
  if (a !== b) failures.push(`${what}: got ${a}, want ${b}`);
}

interface Run {
  transport: NativeHostTransport;
  root: NativeRoot;
  says: Extract<NativeEvent, { type: "protocol" }> | null;
  settles: Array<(scene: string) => void>;
  layouts: Array<(nodes: LayoutNode[]) => void>;
}

function start(retain: boolean): Run {
  const run: Run = {
    transport: spawnNativeHost(binary as string, {
      title: "focus check",
      width: 500,
      height: 320,
      env: {
        MIRIN_METAL_CHECK: "1",
        MIRIN_METAL_TRACE_SCENE: "1",
        ...(retain ? {} : { MIRIN_METAL_RETAIN: "0" }),
      },
    }),
    root: null as unknown as NativeRoot,
    says: null,
    settles: [],
    layouts: [],
  };
  run.transport.onEvent((event) => {
    if (event.type === "protocol") run.says = event;
    if (event.type === "settled") run.settles.shift()?.(event.scene ?? "");
    if (event.type === "layout") run.layouts.shift()?.(event.nodes);
  });
  run.root = render(<App />, run.transport);
  return run;
}

/** Settle until a round brings nothing new; the digest of the frame settled into. */
async function settled(run: Run): Promise<string> {
  let scene = "";
  for (let round = 0; round < 3; round += 1) {
    const answer = new Promise<string>((resolve) => run.settles.push(resolve));
    run.transport.simulate({ kind: "settle" });
    scene = await Promise.race([answer, Bun.sleep(30_000).then(() => "timeout")]);
    await Bun.sleep(0);
  }
  return scene;
}

/** Where the host painted the node with `testID`. */
async function painted(run: Run, testID: string): Promise<LayoutNode | null> {
  const answer = new Promise<LayoutNode[]>((resolve) => run.layouts.push(resolve));
  run.transport.simulate({ kind: "layout" });
  const nodes = await Promise.race([answer, Bun.sleep(30_000).then(() => [] as LayoutNode[])]);
  return nodes.find((node) => node.id === run.root.nodeId(testID)) ?? null;
}

/** What the app heard since the last look. */
function take(): string[] {
  return heard.splice(0);
}

async function keyboard(run: Run): Promise<void> {
  const { transport } = run;
  await settled(run);
  take();
  tabRefs.b.current?.focus({ visible: true });
  await settled(run);
  expect("focus() with a ring", take(), ["b focused ring"]);
  transport.simulate({ kind: "key", keystroke: "end" });
  await settled(run);
  expect("End", take(), ["press c", "b blurred", "c focused ring"]);
  transport.simulate({ kind: "key", keystroke: "home" });
  await settled(run);
  expect("Home", take(), ["press a", "c blurred", "a focused ring"]);
  transport.simulate({ kind: "key", keystroke: "escape" });
  await settled(run);
  expect("Escape on a focused view", take(), ["window escape"]);
  field.current?.focus({ visible: false });
  await settled(run);
  expect("a field's focus()", take(), ["a blurred", "field focused"]);
  transport.simulate({ kind: "key", keystroke: "escape" });
  await settled(run);
  expect("Escape in a field", take(), ["field Escape"]);
  tabRefs.a.current?.blur();
  await settled(run);
  expect("blur() of a view without the keyboard", take(), []);
  field.current?.blur();
  await settled(run);
  expect("blur()", take(), ["field blurred"]);
  transport.simulate({
    kind: "accessaction",
    id: run.root.nodeId("slider") ?? "",
    action: "increment",
  });
  await settled(run);
  expect("a screen reader's step", take(), ["slider increment"]);
}

/** The frames the card settles into as the pointer comes, presses, lets go and leaves. */
async function looks(run: Run): Promise<string[]> {
  const { transport, root } = run;
  const head = root.nodeId("head") ?? "";
  const scenes = [await settled(run)];
  // Inside the card, below its head: the card is hovered, the text's own view isn't.
  const card = await painted(run, "card");
  transport.simulate({
    kind: "move",
    x: (card?.x ?? 0) + 4,
    y: (card?.y ?? 0) + (card?.height ?? 0) - 3,
  });
  scenes.push(await settled(run));
  transport.simulate({ kind: "move", id: head });
  scenes.push(await settled(run));
  transport.simulate({ kind: "down", id: head });
  scenes.push(await settled(run));
  transport.simulate({ kind: "up" });
  scenes.push(await settled(run));
  transport.simulate({ kind: "move", x: 490, y: 310 });
  scenes.push(await settled(run));
  expect("a click on the card", take(), ["press card"]);
  return scenes;
}

const frames: string[][] = [];
for (const retain of [true, false]) {
  const run = start(retain);
  await settled(run);
  const says = run.says;
  for (const flag of ["focusCommands", "focusEvents", "groupEnds", "accessRoles", "stateLooks"]) {
    expect(`protocol says ${flag}`, says?.[flag as keyof typeof says], true);
  }
  take();
  if (retain) await keyboard(run);
  const [rest, card, head, down, up, away] = await looks(run);
  expect("the card hovered draws its border", card !== rest, true);
  expect("its text's view hovered draws the text's color", head !== card, true);
  expect("pressed draws the pressed look", down !== head, true);
  expect("let go, as hovered", up, head);
  expect("left, as before", away, rest);
  frames.push([rest, card, head, down, up, away] as string[]);
  run.root.unmount();
  await Bun.sleep(100);
}
expect("kept subtrees draw what whole frames draw", frames[0], frames[1]);

if (failures.length > 0) {
  for (const failure of failures) console.error(`focus check: ${failure}`);
  process.exit(1);
}
console.log("focus check: ok");
process.exit(0);
