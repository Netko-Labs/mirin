/**
 * What every scene reads: the palette (dark or light), whether the window is
 * wide (the breakpoint), the overlay layer portals render into, and seeded
 * words, so a scene lays out the same text on every run.
 */

import { createContext, useContext } from "react";

export interface Palette {
  bg: string;
  panel: string;
  raised: string;
  border: string;
  text: string;
  muted: string;
  faint: string;
  hover: string;
  accent: string;
  accentText: string;
  accentSoft: string;
  success: string;
  warning: string;
  danger: string;
  scrim: string;
}

export const DARK: Palette = {
  bg: "#09090b",
  panel: "#18181b",
  raised: "#202024",
  border: "#27272a",
  text: "#fafafa",
  muted: "#a1a1aa",
  faint: "#52525b",
  hover: "#27272a",
  accent: "#3b82f6",
  accentText: "#ffffff",
  accentSoft: "#1e3a8a",
  success: "#22c55e",
  warning: "#f59e0b",
  danger: "#ef4444",
  scrim: "#000000aa",
};

export const LIGHT: Palette = {
  bg: "#ffffff",
  panel: "#f4f4f5",
  raised: "#ffffff",
  border: "#e4e4e7",
  text: "#09090b",
  muted: "#71717a",
  faint: "#a1a1aa",
  hover: "#e4e4e7",
  accent: "#2563eb",
  accentText: "#ffffff",
  accentSoft: "#dbeafe",
  success: "#16a34a",
  warning: "#d97706",
  danger: "#dc2626",
  scrim: "#00000066",
};

/** The width under which the shell and the scenes take their narrow layout. */
export const BREAKPOINT = 1000;

export interface Shell {
  theme: Palette;
  dark: boolean;
  /** The window is at least `BREAKPOINT` wide. */
  wide: boolean;
  /** The window-wide layer overlays portal into (null before it mounts). */
  layer: unknown;
}

export const ShellContext = createContext<Shell>({
  theme: DARK,
  dark: true,
  wide: true,
  layer: null,
});

export function useShell(): Shell {
  return useContext(ShellContext);
}

const WORDS = (
  "metal layout frame retained subtree glyph window surface compositor anchor scroll offset " +
  "column row grid track span shadow border radius portal overlay hover press focus caret " +
  "selection baseline wrap truncate ellipsis breakpoint narrow wide pixel device scale theme " +
  "palette accent muted panel sidebar header footer toolbar badge avatar card list table cell " +
  "header inbox message thread reply draft archive calendar event week month today tomorrow " +
  "kanban backlog review shipped blocked dashboard revenue latency throughput p95 median " +
  "settings profile account billing invoice export import sync offline online pending"
).split(" ");

/** A seeded generator (mulberry32): the same seed gives the same numbers. */
export function rng(seed: number): () => number {
  let state = (seed * 2654435761) | 0;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** `count` words chosen by `seed`. */
export function words(seed: number, count: number): string {
  const next = rng(seed);
  return Array.from({ length: count }, () => WORDS[Math.floor(next() * WORDS.length)]).join(" ");
}

/** A sentence of 4 to 4 + `spread` words, capitalized, with a full stop. */
export function sentence(seed: number, spread = 10): string {
  const text = words(seed, 4 + Math.floor(rng(seed + 7)() * spread));
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}.`;
}

/** A paragraph of `count` sentences. */
export function paragraph(seed: number, count: number): string {
  return Array.from({ length: count }, (_, index) => sentence(seed * 31 + index, 14)).join(" ");
}

/** A whole number in [0, `max`) chosen by `seed`. */
export function pick(seed: number, max: number): number {
  return Math.floor(rng(seed)() * max);
}
