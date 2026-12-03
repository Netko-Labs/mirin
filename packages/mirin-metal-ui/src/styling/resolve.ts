/**
 * One Metal style from a part's three sources, in order: the behavior's own
 * style, then `className` (translated against the part's `data-*`
 * attributes by a registered resolver, `/tailwind`'s `TailwindStyles`), then
 * `style`. Either may be a function of the part's state. Without a resolver
 * a `className` does nothing and warns once in development.
 */

import type { TextInputStyle, TextStyle, ViewStyle } from "@mirinjs/metal";
import { createContext, useContext } from "react";
import type { Tokens } from "./theme.ts";

export type DataValue = string | boolean | undefined;
/** A part's state as attributes: `{ state: "checked", disabled: true }`. */
export type DataAttrs = Record<string, DataValue>;

/** What a `className` resolves to. `hidden` (Tailwind's `hidden`, `sr-only`) renders nothing. */
export interface ClassStyle {
  view: ViewStyle;
  text: TextStyle;
  /** What only a text field takes (`placeholder:text-*`). */
  input?: TextInputStyle;
  hidden?: boolean;
}

/** Translates a class list for one element, given its attributes (`data-state`, …). */
export type ClassResolver = (
  className: string,
  attrs: Record<string, string>,
  tokens: Tokens,
) => ClassStyle;

export const ClassResolverContext = createContext<ClassResolver | null>(null);

export type StyleInput<S> = ViewStyle | ((state: S) => ViewStyle);
export type ClassInput<S> = string | ((state: S) => string);

const kebab = (key: string): string =>
  key.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);

/** `{ state: "open", disabled: true, side: undefined }` → `{ "data-state": "open", "data-disabled": "" }`. */
export function dataAttributes(data: DataAttrs): Record<string, string> {
  const attrs: Record<string, string> = {};
  for (const [key, value] of Object.entries(data)) {
    if (value === undefined || value === false) continue;
    attrs[`data-${kebab(key)}`] = value === true ? "" : value;
  }
  return attrs;
}

let warned = false;
function warnNoResolver(): void {
  if (warned || process.env.NODE_ENV === "production") return;
  warned = true;
  console.warn(
    "@mirinjs/metal-ui: a part has a className but no class resolver is mounted; " +
      "wrap the app in <TailwindStyles> from @mirinjs/metal-ui/tailwind, or use style.",
  );
}

export interface ResolveInput<S> {
  state: S;
  data: DataAttrs;
  base?: ViewStyle;
  className?: ClassInput<S>;
  style?: StyleInput<S>;
  textStyle?: TextStyle;
}

export interface Resolved {
  style: ViewStyle;
  textStyle?: TextStyle;
  input?: TextInputStyle;
  hidden: boolean;
}

/** Merge a part's style sources. Pure, given the resolver and tokens. */
export function resolveStyle<S>(
  input: ResolveInput<S>,
  resolver: ClassResolver | null,
  tokens: Tokens,
): Resolved {
  const className =
    typeof input.className === "function" ? input.className(input.state) : input.className;
  let classes: ClassStyle | null = null;
  if (className) {
    if (resolver) classes = resolver(className, dataAttributes(input.data), tokens);
    else warnNoResolver();
  }
  const own = typeof input.style === "function" ? input.style(input.state) : input.style;
  const style = { ...input.base, ...classes?.view, ...own };
  const hasText = classes && Object.keys(classes.text).length > 0;
  const textStyle =
    hasText || input.textStyle ? { ...classes?.text, ...input.textStyle } : undefined;
  const fieldOnly =
    classes?.input && Object.keys(classes.input).length > 0 ? classes.input : undefined;
  return {
    style,
    ...(textStyle ? { textStyle } : {}),
    ...(fieldOnly ? { input: fieldOnly } : {}),
    hidden: classes?.hidden === true,
  };
}

export function useClassResolver(): ClassResolver | null {
  return useContext(ClassResolverContext);
}
