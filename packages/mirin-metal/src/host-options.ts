import type { NativeEventTimeline } from "./event-timeline.ts";
import type { TitleBarStyle } from "./types.ts";

/**
 * A Wayland layer-shell surface (a panel, dock or launcher) or a session
 * lock. A `{ role: "lock" }` surface takes only `opaque` and `output` and
 * unlocks through `unlock()`.
 */
export type SurfaceOptions = LayerSurfaceOptions | LockSurfaceOptions;

export interface LockSurfaceOptions {
  role: "lock";
  /** As a layer surface's (`LayerSurfaceOptions.opaque`). */
  opaque?: boolean;
  /**
   * The screen it covers, by output name; the first the compositor
   * advertised when unset. A screen the host doesn't know yet (plugged in a
   * moment ago) is waited for, up to 3 s; if it never comes the host opens
   * nothing and ends, never covering another screen instead. A lock screen on
   * every screen is one host per screen (the compositor takes a lock from
   * each, and unlocks them all at the first unlock).
   */
  output?: string;
}

export interface LayerSurfaceOptions {
  role?: "layer";
  /** Stacking layer; default `top`. */
  layer?: "background" | "bottom" | "top" | "overlay";
  /** Output edges to attach to; both opposite edges stretch along that axis. */
  anchor?: Array<"top" | "bottom" | "left" | "right">;
  /** Px other windows avoid along the anchored edge; -1 ignores other zones. */
  exclusiveZone?: number;
  /** Keyboard focus policy; default `none`. */
  keyboard?: "none" | "on-demand" | "exclusive";
  /** Px from the anchored edges. */
  margin?: number | { top?: number; right?: number; bottom?: number; left?: number };
  /** The surface's purpose for the compositor; defaults to the title. */
  namespace?: string;
  /**
   * The screen to show on, by its output name ("eDP-1", "DP-2"); the
   * compositor picks when unset. A screen the host doesn't know yet (plugged
   * in a moment ago) is waited for, up to 3 s; if it never comes the host
   * opens nothing and ends (open it again), never showing on another
   * screen. For a
   * surface on every screen, open one host per screen.
   */
  output?: string;
  /**
   * The app paints every pixel of the surface, with no alpha (a bar with a
   * solid background, a login screen). It is then opened opaque, as a window
   * is: the compositor need not blend it over what is behind, and its text
   * can be antialiased by subpixels (`textAntialiasing: "subpixel"`), which
   * needs the colour behind each glyph to be the surface's own. Whatever is
   * left unpainted is black, and a translucent color is over black, so a
   * surface with rounded corners, a shadow or a see-through background is
   * not one. Default false: transparent where its tree is, text in grays.
   * A host from before it (no `opaqueSurface` in its `protocol` event; the
   * binary does not name `MIRIN_METAL_OPAQUE_SURFACE`) refuses a surface
   * that says it, so a deferred host's is asked only after that event.
   */
  opaque?: boolean;
}

export interface NativeHostOptions {
  /** Window title (`MIRIN_METAL_TITLE`). */
  title?: string;
  /**
   * App id the compositor groups windows by, usually the manifest `id`
   * (`MIRIN_METAL_APP_ID`).
   */
  appId?: string;
  /**
   * The app's name for screen readers: what Orca says for the application
   * (`MIRIN_METAL_APP_NAME`). Defaults to the first window's title. A host
   * from before it ignores it.
   */
  appName?: string;
  /**
   * Privileged APIs (`MIRIN_METAL_CAPABILITIES`). `shell.toplevels` follows
   * every window and enables `onToplevel` and `toplevel()` on the transport.
   */
  capabilities?: Array<"shell.toplevels">;
  /** Initial window size in px (`MIRIN_METAL_SIZE`). */
  width?: number;
  height?: number;
  /**
   * The smallest the person can make the window, in px
   * (`MIRIN_METAL_MIN_SIZE`, `xdg_toplevel.set_min_size`): an app whose layout
   * stops working below it. Both or neither. Windows only; a host from before
   * it ignores it.
   */
  minWidth?: number;
  minHeight?: number;
  /** Open a layer-shell surface instead of a window (`MIRIN_METAL_SURFACE`). */
  surface?: SurfaceOptions;
  /**
   * `"unified"` runs the app's content up to the window's top edge, with the
   * compositor's window controls drawn over it (`MIRIN_METAL_TITLEBAR`;
   * default `"standard"`). Only Dashi's compositor does this; elsewhere it
   * falls back to the standard title bar. Read the result with
   * `useWindowChrome()`.
   */
  titleBar?: TitleBarStyle;
  /**
   * Start with Reduce Motion on (`MIRIN_METAL_REDUCE_MOTION=1`): pulsing
   * views stand still until `setReduceMotion(false)`.
   */
  reduceMotion?: boolean;
  /**
   * Whether fields' carets blink (`MIRIN_METAL_CARET_BLINK=0` when false):
   * on unless said; off, every caret is steady until `setCaretBlink(true)`.
   * A host from before it ignores it.
   */
  caretBlink?: boolean;
  /**
   * Answer closes from outside (the compositor's close control, a shell's
   * close or quit) yourself (`MIRIN_METAL_CLOSE=ask`): the window stays and
   * a `close-request` event arrives; `close()` closes it, or the app asks
   * first (unsaved changes, a running job). A host from before it closes at
   * once. Windows only; ignored for surfaces and deferred hosts.
   */
  askToClose?: boolean;
  /**
   * How the host antialiases text (`MIRIN_METAL_TEXT`): `"grayscale"`, the
   * default on Linux and the supported one, or `"subpixel"` (sharper on a
   * panel of horizontal red, green, blue stripes; colour fringes on any
   * other, and in a screenshot). Unset, the driver's own environment
   * decides, else the host's default. It is chosen here, as the host
   * starts, and holds for its life: a host kept warm (`deferred`) opens
   * every window in it, and changing it means a new host. A window that is
   * not opaque (a layer or lock surface that does not say `opaque`) draws
   * grays either way.
   */
  textAntialiasing?: "grayscale" | "subpixel";
  /**
   * Font files the app bundles, as absolute paths (`MIRIN_METAL_FONT_FILES`):
   * the host registers them as it starts, so a family no one installed can
   * be named, as `displayFont` does. A file that is missing or not a font is
   * passed over, said on stderr. A host from before it ignores them.
   */
  fonts?: string[];
  /**
   * The family words are set in (`MIRIN_METAL_FONT`): one of `fonts`, or an
   * installed family; else fontconfig's `sans-serif`. Without it the
   * environment's `MIRIN_METAL_FONT` decides (Dashi's session names Inter).
   */
  font?: string;
  /**
   * The family `fontFamily: "display"` is set in (`MIRIN_METAL_DISPLAY_FONT`):
   * one of `fonts`, or an installed family; else the words' own display cut.
   */
  displayFont?: string;
  /**
   * The family `fontFamily: "monospace"` and `<TextGrid>` are set in
   * (`MIRIN_METAL_MONO_FONT`): one of `fonts`, or an installed family; else
   * fontconfig's `monospace`, Menlo on macOS and Consolas on Windows.
   */
  monoFont?: string;
  /** Extra environment for the host process. */
  env?: Record<string, string>;
  /**
   * Start the host with no window (`MIRIN_METAL_DEFERRED`): its GPU context
   * and fonts load now, and `open()` on the transport shows the window at
   * once later. A shell keeps one warm this way for its menus and sheets.
   * The window options here (title, size, surface, …) are then ignored.
   */
  deferred?: boolean;
  /**
   * Receive the host's stderr line by line (logs, `MIRIN_METAL_TRACE` timing)
   * instead of inheriting it.
   */
  onStderr?: (line: string) => void;
  /** Opt in to host frame tracing and a bounded, in-memory interaction timeline. */
  timeline?: NativeEventTimeline;
}
