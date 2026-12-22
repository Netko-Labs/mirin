/** A script of bench/, defaulting to layout-check.tsx. */
export type Check = { name: string; args: string[]; script?: string };

const glyphs = [
  "--env-a=MIRIN_METAL_TRACE_SCENE_GLYPHS=1",
  "--env-b=MIRIN_METAL_TRACE_SCENE_GLYPHS=1",
];

/** The visible set needs a real desktop. The full suite needs Wayland and wlr-layer-shell. */
export function gateSet(host: string, reference: string | undefined, visible: boolean): Check[] {
  const layouts = ["grid", "scenes", "scroll", "scroll-fractional"];
  const all = [...layouts, "across"];
  const against: Check[] = reference
    ? (visible ? all : layouts).map((app) => ({
        name: `layout ${app} vs reference`,
        args: [app, host, reference, ...(visible ? ["--scene", ...glyphs] : [])],
      }))
    : [];
  const retained: Check[] = (visible ? ["native"] : ["1", "1.25", "1.5"]).flatMap((scale) =>
    all.map((app) => ({
      name: `scene ${app} @${scale} retained vs not`,
      args: [
        app,
        host,
        host,
        "--scene",
        "--env-b=MIRIN_METAL_RETAIN=0",
        ...(visible
          ? glyphs
          : [`--env-a=MIRIN_METAL_SCALE=${scale}`, `--env-b=MIRIN_METAL_SCALE=${scale}`]),
      ],
    })),
  );
  const reopen: Check = {
    name: "window opens again after a hide",
    args: [host],
    script: "reopen.ts",
  };
  const hideRace: Check = {
    name: "surface hidden as it opens, opened as it hides",
    args: [host, "--rounds=40", "--gpu-errors"],
    script: "hide-race.ts",
  };
  const scroll: Check = {
    name: "scroll offset read and written, rows changing",
    args: [host],
    script: "scroll-check.tsx",
  };
  const focus: Check = {
    name: "keyboard, focus events and pressed looks",
    args: [host],
    script: "focus-check.tsx",
  };
  const surfaceText: Check = {
    name: "text by subpixels on an opaque surface only",
    args: [host],
    script: "surface-text.ts",
  };
  return visible
    ? [...against, ...retained, reopen, scroll, focus]
    : [...against, ...retained, reopen, hideRace, scroll, focus, surfaceText];
}
