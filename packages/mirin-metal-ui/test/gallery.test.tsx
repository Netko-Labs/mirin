/** @jsxImportSource react */
/**
 * The gallery mounts in both looks and modes, and its layers open from
 * either side: it is the parts' worked example, so it must not rot.
 */

import { afterEach, expect, test } from "bun:test";
import { Gallery } from "../gallery/main.tsx";
import { type Harness, mount } from "./harness.ts";

let mounted: Harness | null = null;
afterEach(() => {
  mounted?.unmount();
  mounted = null;
});

for (const mode of ["light", "dark"] as const) {
  test(`renders both looks (${mode})`, async () => {
    mounted = await mount(<Gallery mode={mode} />);
    expect(mounted.nodeId("styled")).toBeDefined();
    expect(mounted.nodeId("classes")).toBeDefined();
    // Each side's radio group and select say it.
    expect(mounted.texts().filter((text) => text === "Medium")).toHaveLength(4);
  });
}

test("a menu opens and a toast shows", async () => {
  mounted = await mount(<Gallery />);
  // Both sides' listboxes say every fruit; an open menu says them once more.
  const cherries = (): number => mounted?.texts().filter((text) => text === "Cherry").length ?? 0;
  expect(cherries()).toBe(2);
  await mounted.pressText("Menu");
  expect(cherries()).toBe(3);
  await mounted.windowKey("escape");
  expect(cherries()).toBe(2);
  await mounted.pressText("Save");
  expect(mounted.hasText("Saved")).toBe(true);
});
