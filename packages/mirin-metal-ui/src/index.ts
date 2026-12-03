/**
 * @mirinjs/metal-ui: behaviors without a look for Metal apps. Parts, the
 * window layer and the theme; `/behaviors` and `/kernel` to compose your
 * own; `/tailwind` to style parts with classes; `/icons` for lucide.
 */

export { LayerHost, type LayerHostValue, useLayerHost } from "./behaviors/layer-host.tsx";
export type {
  ChangeDetails,
  ControlFlags,
  PartProps,
  PartState,
  Preventable,
} from "./kernel/index.ts";
export * from "./parts/index.ts";
export type { ClassInput, DataAttrs, StyleInput } from "./styling/resolve.ts";
export {
  type ColorTokens,
  defaultTokens,
  ThemeProvider,
  type ThemeProviderProps,
  type Tokens,
  useTheme,
} from "./styling/theme.ts";
