/**
 * Tailwind class strings → Metal styles. Variants are evaluated against the
 * element's attributes (see `variants.ts`); utilities are translated by
 * `utilities.ts`. A class string is split once and its style kept per theme
 * and variant outcome (`cache.ts`): elements read the kept style through
 * `styleFor`; `translate` builds a fresh one a caller may change.
 */

export { clearStyleCache, styleFor, translateFresh as translate, tw } from "./cache.ts";
export { spacing } from "./scale.ts";
export { color, type Display, type TwStyle } from "./utilities.ts";
export { breakpointFloor, emptyState, type StyleState } from "./variants.ts";
