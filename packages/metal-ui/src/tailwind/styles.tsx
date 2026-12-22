/**
 * Tailwind class strings for parts, opt in: mount `<TailwindStyles>` once
 * and every part's `className` resolves through the translator, its variants
 * (`data-[state=open]:`, `data-disabled:`, `dark:`, `sm:`) checked against
 * the part's own attributes. Apps that only use `style` never load this.
 *
 * Limits: no `peer-*`, `even:`/`odd:` or descendant selectors; `hover:` sets
 * the background only (the host draws it, in the same frame); no
 * transitions, transforms or `ring-*` (the ring is Metal's `focusRingColor`);
 * one radius per view.
 */

import type { ReactElement, ReactNode } from "react";
import { useMemo } from "react";
import { useLayerHost } from "../behaviors/layer-host.tsx";
import { type ClassResolver, ClassResolverContext, type ClassStyle } from "../styling/resolve.ts";
import type { Tokens } from "../styling/theme.ts";
import { styleFor, type TwStyle } from "./lib/index.ts";
import type { ThemeTokens } from "./lib/tokens.ts";

const translated = new WeakMap<Tokens, ThemeTokens>();

/** The translator's token names (shadcn's CSS variables) from a token set. */
export function translatorTokens(tokens: Tokens): ThemeTokens {
  const kept = translated.get(tokens);
  if (kept) return kept;
  const c = tokens.color;
  const mapped: ThemeTokens = {
    background: c.background,
    foreground: c.foreground,
    card: c.background,
    cardForeground: c.foreground,
    popover: c.popover,
    popoverForeground: c.popoverForeground,
    primary: c.primary,
    primaryForeground: c.primaryForeground,
    secondary: c.muted,
    secondaryForeground: c.foreground,
    muted: c.muted,
    mutedForeground: c.mutedForeground,
    accent: c.accent,
    accentForeground: c.accentForeground,
    destructive: c.destructive,
    border: c.border,
    input: c.input,
    ring: c.ring,
    chart1: c.primary,
    chart2: c.accent,
    chart3: c.mutedForeground,
    chart4: c.destructive,
    chart5: c.ring,
    sidebar: c.background,
    sidebarForeground: c.foreground,
    sidebarPrimary: c.primary,
    sidebarPrimaryForeground: c.primaryForeground,
    sidebarAccent: c.accent,
    sidebarAccentForeground: c.accentForeground,
    sidebarBorder: c.border,
    sidebarRing: c.ring,
  };
  translated.set(tokens, mapped);
  return mapped;
}

/** A translated class list as one view style: `flex` is a row unless `flex-col`, `space-*` a gap. */
export function toClassStyle(tw: TwStyle): ClassStyle {
  const view = { ...tw.view };
  const isFlex = tw.display === "flex" || tw.display === "inline-flex";
  if (tw.direction) view.flexDirection = tw.direction;
  else if (isFlex) view.flexDirection = "row";
  if (view.gap === undefined) {
    const space = tw.spaceY ?? tw.spaceX;
    if (space !== undefined) view.gap = space;
  }
  return {
    view,
    text: { ...tw.text },
    input: { ...tw.input },
    hidden: tw.hidden || tw.display === "none",
  };
}

const DEFAULT_WIDTH = 1280;

export function TailwindStyles({ children }: { children?: ReactNode }): ReactElement {
  const width = useLayerHost().size.width || DEFAULT_WIDTH;
  const resolver = useMemo<ClassResolver>(
    () => (className, attrs, tokens) =>
      toClassStyle(
        styleFor(className, translatorTokens(tokens), tokens.radius.md, {
          attrs,
          groups: {},
          dark: tokens.mode === "dark",
          viewportWidth: width,
        }),
      ),
    [width],
  );
  return <ClassResolverContext.Provider value={resolver}>{children}</ClassResolverContext.Provider>;
}

/** Resolve a class list outside a part (a plain view), with the given tokens and attributes. */
export function tw(
  className: string,
  tokens: Tokens,
  attrs: Record<string, string> = {},
): ClassStyle {
  return toClassStyle(
    styleFor(className, translatorTokens(tokens), tokens.radius.md, {
      attrs,
      groups: {},
      dark: tokens.mode === "dark",
      viewportWidth: DEFAULT_WIDTH,
    }),
  );
}
