/**
 * Host components. Normal React usage:
 *
 *   <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
 *     <Text style={{ fontSize: 28 }}>hello</Text>
 *     <TextInput value={sql} onChangeText={setSql} multiline />
 *   </View>
 *
 * They resolve to the renderer's host element types; only this renderer can
 * mount them. In production, `jsx` passes props through without the extra
 * copy that `createElement` would make for every host element.
 */

import { createContext, type ReactElement, useContext } from "react";
import { jsx } from "react/jsx-runtime";
import type {
  DotsProps,
  EmbedProps,
  ImageProps,
  SvgProps,
  TextGridProps,
  TextInputDefaultProps,
  TextInputProps,
  TextProps,
  ViewProps,
} from "./types.ts";

export const VIEW_TYPE = "mirin-view";
export const TEXT_TYPE = "mirin-text";
export const INPUT_TYPE = "mirin-input";
export const SVG_TYPE = "mirin-svg";
export const IMAGE_TYPE = "mirin-image";
export const DOTS_TYPE = "mirin-dots";
export const TEXT_GRID_TYPE = "mirin-text-grid";
export const EMBED_TYPE = "mirin-embed";

/**
 * React's `jsx` for a host type of this renderer. Type-only cast: React's
 * types take DOM tags and components, not another renderer's type names.
 */
const hostJsx = jsx as unknown as (type: string, props: object) => ReactElement;

// In development React installs a non-enumerable warning getter on keyed
// components. Copy just those props so jsx never treats the getter as a
// second key on the host element. Avoid copying props in production.
const host =
  process.env.NODE_ENV === "production"
    ? hostJsx
    : (type: string, props: object): ReactElement =>
        hostJsx(type, Object.hasOwn(props, "key") ? { ...props } : props);

export function View(props: ViewProps): ReactElement {
  return host(VIEW_TYPE, props);
}

export function Text(props: TextProps): ReactElement {
  return host(TEXT_TYPE, props);
}

/**
 * Props every `<TextInput>` below it takes unless it passes its own, as a theme gives
 * them: `<TextInputDefaults.Provider value={{ selectionColor, selectionTextColor }}>`.
 */
export const TextInputDefaults = createContext<TextInputDefaultProps>({});

export function TextInput(props: TextInputProps): ReactElement {
  const defaults = useContext(TextInputDefaults);
  const selectionColor = props.selectionColor ?? defaults.selectionColor;
  const selectionTextColor = props.selectionTextColor ?? defaults.selectionTextColor;
  if (selectionColor === undefined && selectionTextColor === undefined)
    return host(INPUT_TYPE, props);
  return host(INPUT_TYPE, {
    ...props,
    ...(selectionColor === undefined ? {} : { selectionColor }),
    ...(selectionTextColor === undefined ? {} : { selectionTextColor }),
  });
}

/** A vertically scrolling `<View>`. */
export function ScrollView(props: ViewProps): ReactElement {
  return host(VIEW_TYPE, {
    ...props,
    style: { ...props.style, overflow: "scroll" },
  });
}

/** A vector icon from inline SVG markup, tinted with `color`. */
export function Svg(props: SvgProps): ReactElement {
  return host(SVG_TYPE, props);
}

/** A raster image from a local file. */
export function Image(props: ImageProps): ReactElement {
  return host(IMAGE_TYPE, props);
}

/** A row or field of dots, drawn by the host in one paint (see `DotsProps`). */
export function Dots(props: DotsProps): ReactElement {
  return host(DOTS_TYPE, props);
}

/** Text in fixed cells, drawn by the host in one paint (see `TextGridProps`). */
export function TextGrid(props: TextGridProps): ReactElement {
  return host(TEXT_GRID_TYPE, props);
}

/** What another process draws, such as a web page (see `EmbedProps`). */
export function Embed(props: EmbedProps): ReactElement {
  return host(EMBED_TYPE, props);
}
