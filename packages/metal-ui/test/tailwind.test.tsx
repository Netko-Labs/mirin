/**
 * Parts styled with Tailwind classes: variants are checked against the
 * part's own `data-*` attributes, tokens come from the theme, and `style`
 * still wins over classes.
 */

import { afterEach, expect, test } from "bun:test";
import { Switch, Toggle } from "../src/parts/index.ts";
import { defaultTokens, ThemeProvider } from "../src/styling/theme.ts";
import { TailwindStyles, tw } from "../src/tailwind/index.tsx";
import { type Harness, mount, type TreeNode } from "./harness.ts";

let mounted: Harness | null = null;
afterEach(() => {
  mounted?.unmount();
  mounted = null;
});
function find(node: TreeNode | string, id: string | undefined): TreeNode | undefined {
  if (typeof node === "string" || id === undefined) return undefined;
  if (node.props.id === id) return node;
  for (const child of node.children ?? []) {
    const found = find(child, id);
    if (found) return found;
  }
  return undefined;
}

test("data-state variants follow the part, with the theme's tokens", async () => {
  mounted = await mount(
    <TailwindStyles>
      <Switch.Root
        testID="sw"
        className="h-5 w-9 rounded-full bg-input data-[state=checked]:bg-primary"
      >
        <Switch.Thumb
          testID="thumb"
          className="size-4 rounded-full bg-background data-[state=checked]:ml-4"
        />
      </Switch.Root>
    </TailwindStyles>,
  );
  const node = (id: string) =>
    find(mounted?.tree() ?? { type: "view", props: {} }, mounted?.nodeId(id));
  expect(node("sw")?.props.background).toBe(defaultTokens.light.color.input);
  expect(node("sw")?.props.height).toBe(20);
  expect(node("thumb")?.props.marginLeft).toBeUndefined();
  await mounted.press("sw");
  expect(node("sw")?.props.background).toBe(defaultTokens.light.color.primary);
  expect(node("thumb")?.props.marginLeft).toBe(16);
});

test("dark tokens, and style over classes", async () => {
  mounted = await mount(
    <ThemeProvider mode="dark">
      <TailwindStyles>
        <Toggle
          testID="t"
          className="bg-primary rounded-md"
          style={({ on }) => ({ opacity: on ? 1 : 0.5 })}
        />
      </TailwindStyles>
    </ThemeProvider>,
  );
  const node = find(mounted.tree(), mounted.nodeId("t"));
  expect(node?.props.background).toBe(defaultTokens.dark.color.primary);
  expect(node?.props.opacity).toBe(0.5);
});

test("tw() for a plain view: flex is a row, space-y a gap, hover a host-drawn background", () => {
  const style = tw("flex items-center space-y-2 hover:bg-accent", defaultTokens.light);
  expect(style.view.flexDirection).toBe("row");
  expect(style.view.gap).toBe(8);
  expect(style.view.hoverBackgroundColor).toBe(defaultTokens.light.color.accent);
  expect(tw("hidden", defaultTokens.light).hidden).toBe(true);
});

test("hover and active become host-drawn looks; focus and highlight read the part's attributes", () => {
  const c = defaultTokens.light.color;
  const looks = tw(
    "hover:border-ring hover:text-primary active:bg-muted active:border-input",
    defaultTokens.light,
  );
  expect(looks.view.hoverBorderColor).toBe(c.ring);
  expect(looks.text.hoverColor).toBe(c.primary);
  expect(looks.view.pressedBackgroundColor).toBe(c.muted);
  expect(looks.view.pressedBorderColor).toBe(c.input);
  const keyed = "data-[highlighted]:bg-accent focus-visible:border-ring disabled:opacity-50";
  expect(tw(keyed, defaultTokens.light).view.backgroundColor).toBeUndefined();
  const on = tw(keyed, defaultTokens.light, {
    "data-highlighted": "",
    "data-focus-visible": "",
    "data-disabled": "",
  });
  expect(on.view.backgroundColor).toBe(c.accent);
  expect(on.view.borderColor).toBe(c.ring);
  expect(on.view.opacity).toBe(0.5);
});
