/**
 * What the Tailwind translator (`tw/`) and the icons read of a theme: the
 * colour tokens a class like `bg-primary` names, the radius `rounded-lg`
 * scales from, light or dark, and the window width breakpoints answer to.
 * The shadcn theme presets and their provider were removed with the shadcn
 * port; one default set of tokens is left (`defaultTokens`, the neutral dark
 * palette the port defaulted to), and `StyleThemeContext` for an app to give
 * its own.
 */

import { createContext, useContext } from "react";

/** The colour tokens a class names (`muted-foreground` → `mutedForeground`), as `#RRGGBB[AA]`. */
export interface ThemeTokens {
  background: string;
  foreground: string;
  card: string;
  cardForeground: string;
  popover: string;
  popoverForeground: string;
  primary: string;
  primaryForeground: string;
  secondary: string;
  secondaryForeground: string;
  muted: string;
  mutedForeground: string;
  accent: string;
  accentForeground: string;
  destructive: string;
  border: string;
  input: string;
  ring: string;
  chart1: string;
  chart2: string;
  chart3: string;
  chart4: string;
  chart5: string;
  sidebar: string;
  sidebarForeground: string;
  sidebarPrimary: string;
  sidebarPrimaryForeground: string;
  sidebarAccent: string;
  sidebarAccentForeground: string;
  sidebarBorder: string;
  sidebarRing: string;
}

/** The default tokens: shadcn/ui's neutral palette, dark. */
export const defaultTokens: ThemeTokens = {
  background: "#0a0a0a",
  foreground: "#fafafa",
  card: "#171717",
  cardForeground: "#fafafa",
  popover: "#171717",
  popoverForeground: "#fafafa",
  primary: "#e5e5e5",
  primaryForeground: "#171717",
  secondary: "#262626",
  secondaryForeground: "#fafafa",
  muted: "#262626",
  mutedForeground: "#a1a1a1",
  accent: "#262626",
  accentForeground: "#fafafa",
  destructive: "#ff6467",
  border: "#ffffff1a",
  input: "#ffffff26",
  ring: "#737373",
  chart1: "#d4d4d4",
  chart2: "#737373",
  chart3: "#525252",
  chart4: "#404040",
  chart5: "#262626",
  sidebar: "#171717",
  sidebarForeground: "#fafafa",
  sidebarPrimary: "#1447e6",
  sidebarPrimaryForeground: "#fafafa",
  sidebarAccent: "#262626",
  sidebarAccentForeground: "#fafafa",
  sidebarBorder: "#ffffff1a",
  sidebarRing: "#737373",
};

/**
 * What styling reads of the theme. `viewportWidth` is the widest breakpoint
 * the window has reached (`breakpointFloor` in `tw/`), not its width.
 */
export interface StyleTheme {
  colors: ThemeTokens;
  /** `--radius`, in px. */
  radius: number;
  mode: "light" | "dark";
  viewportWidth: number;
}

export const defaultStyleTheme: StyleTheme = {
  colors: defaultTokens,
  radius: 10,
  mode: "dark",
  viewportWidth: 1280,
};

/** The theme icons style themselves by; `defaultStyleTheme` where none is given. */
export const StyleThemeContext = createContext<StyleTheme>(defaultStyleTheme);

export function useStyleTheme(): StyleTheme {
  return useContext(StyleThemeContext);
}
