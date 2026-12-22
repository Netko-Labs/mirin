import { expect, test } from "bun:test";
import { gateSet } from "../bench/lib/gate-set.ts";

test("the full gates keep the Wayland surface checks and all forced scales", () => {
  const all = gateSet("current", "before", false);
  expect(all).toHaveLength(24);
  expect(all.filter((check) => check.args.includes("before"))).toHaveLength(4);
  for (const scale of ["1", "1.25", "1.5"]) {
    expect(
      all.filter((check) => check.args.includes(`--env-a=MIRIN_METAL_SCALE=${scale}`)),
    ).toHaveLength(5);
  }
  expect(all.map((check) => check.script)).toContain("hide-race.ts");
  expect(all.map((check) => check.script)).toContain("surface-text.ts");
});

test("the portable checks compare reference glyphs and retained frames at native scale", () => {
  const visible = gateSet("current", "before", true);
  expect(visible).toHaveLength(13);
  const layouts = visible.filter((check) => !check.script);
  for (const check of layouts) {
    expect(check.args).toContain("--scene");
    for (const side of ["a", "b"]) {
      expect(check.args).toContain(`--env-${side}=MIRIN_METAL_TRACE_SCENE_GLYPHS=1`);
    }
  }
  expect(layouts.filter((check) => check.args.includes("before"))).toHaveLength(5);
  expect(gateSet("current", undefined, true)).toHaveLength(8);
  expect(visible.filter((check) => check.script).map((check) => check.script)).toEqual([
    "reopen.ts",
    "scroll-check.tsx",
    "focus-check.tsx",
  ]);
});
