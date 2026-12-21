/**
 * The token set every look reads: style functions through `useTheme()`, and
 * the Tailwind translator (`/tailwind`) when it resolves `bg-primary` or
 * `rounded-md`. Names follow the common Tailwind vocabulary so class strings
 * read as expected. metal-ui ships one neutral default for light and dark;
 * a kit (Dashi's, an app's) passes its own.
 */

import type { FontWeight } from "@mirinjs/metal";
import { createContext, createElement, type ReactElement, type ReactNode, useContext } from "react";

export interface ColorTokens {
  background: string;
  foreground: string;
  muted: string;
  mutedForeground: string;
  primary: string;
  primaryForeground: string;
  accent: string;
  accentForeground: string;
  destructive: string;
  destructiveForeground: string;
  popover: string;
  popoverForeground: string;
  border: string;
  input: string;
  ring: string;
  selection: string;
  selectionForeground: string;
}

export interface Tokens {
  /** `#RRGGBB[AA]`. */
  color: ColorTokens;
  /** `rounded-sm` … `rounded-full`, in px. */
  radius: { sm: number; md: number; lg: number; full: number };
  /** Tailwind's spacing unit in px (`p-2` is two of them). */
  space: number;
  font: {
    size: { xs: number; sm: number; md: number; lg: number; xl: number };
    weight: { normal: FontWeight; medium: FontWeight; semibold: FontWeight };
  };
  /** Heights of buttons, fields and rows. */
  control: { height: { sm: number; md: number; lg: number } };
  mode: "light" | "dark";
}

const SHARED = {
  radius: { sm: 4, md: 6, lg: 8, full: 9999 },
  space: 4,
  font: {
    size: { xs: 12, sm: 13, md: 14, lg: 16, xl: 20 },
    weight: { normal: "normal", medium: "medium", semibold: "semibold" },
  },
  control: { height: { sm: 28, md: 32, lg: 36 } },
} satisfies Omit<Tokens, "color" | "mode">;

/** A neutral default: zinc greys, near-black or near-white primary. */
export const defaultTokens: { light: Tokens; dark: Tokens } = {
  light: {
    ...SHARED,
    mode: "light",
    color: {
      background: "#ffffff",
      foreground: "#09090b",
      muted: "#f4f4f5",
      mutedForeground: "#71717a",
      primary: "#18181b",
      primaryForeground: "#fafafa",
      accent: "#f4f4f5",
      accentForeground: "#18181b",
      destructive: "#dc2626",
      destructiveForeground: "#fafafa",
      popover: "#ffffff",
      popoverForeground: "#09090b",
      border: "#e4e4e7",
      input: "#e4e4e7",
      ring: "#a1a1aa",
      selection: "#2563eb33",
      selectionForeground: "#09090b",
    },
  },
  dark: {
    ...SHARED,
    mode: "dark",
    color: {
      background: "#09090b",
      foreground: "#fafafa",
      muted: "#27272a",
      mutedForeground: "#a1a1aa",
      primary: "#fafafa",
      primaryForeground: "#18181b",
      accent: "#27272a",
      accentForeground: "#fafafa",
      destructive: "#ef4444",
      destructiveForeground: "#fafafa",
      popover: "#18181b",
      popoverForeground: "#fafafa",
      border: "#27272a",
      input: "#3f3f46",
      ring: "#71717a",
      selection: "#3b82f655",
      selectionForeground: "#fafafa",
    },
  },
};

const ThemeContext = createContext<Tokens>(defaultTokens.light);

export interface ThemeProviderProps {
  /** One token set, or a pair the `mode` picks from. Defaults to metal-ui's neutral pair. */
  tokens?: Tokens | { light: Tokens; dark: Tokens };
  mode?: "light" | "dark";
  children?: ReactNode;
}

const isPair = (value: ThemeProviderProps["tokens"]): value is { light: Tokens; dark: Tokens } =>
  value !== undefined && "light" in value && "dark" in value;

export function ThemeProvider({
  tokens = defaultTokens,
  mode = "light",
  children,
}: ThemeProviderProps): ReactElement {
  const chosen = isPair(tokens) ? tokens[mode] : tokens;
  return createElement(ThemeContext.Provider, { value: chosen }, children);
}

/** The tokens of the nearest `ThemeProvider` (the light default without one). */
export function useTheme(): Tokens {
  return useContext(ThemeContext);
}
