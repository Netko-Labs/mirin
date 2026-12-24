/** The strings a `<Text>` has in its props, which React makes no nodes for. */

/**
 * A `<Text>`'s children when they are only strings and numbers, one
 * (`{count}`) or several (`#{index}`): React then makes no nodes for them
 * (`shouldSetTextContent`), and the text reads them from its props
 * (`lib/serialize.ts`). Null when there is anything else among them.
 */
export function ownText(children: unknown): string[] | null {
  if (!Array.isArray(children)) {
    if (typeof children === "object" && children !== null) return null;
    return isDrawn(children) ? [String(children)] : [];
  }
  if (!isOwnText(children)) return null;
  return children.filter(isDrawn).map(String);
}

/** Whether `ownText` would answer strings. */
export function isOwnText(children: unknown): boolean {
  if (typeof children !== "object" || children === null) return true;
  if (!Array.isArray(children)) return false;
  for (const child of children) if (typeof child === "object" && child !== null) return false;
  return true;
}

/** Whether two `<Text>`s' children are the same strings, or neither has its own. */
export function isSameText(prev: unknown, next: unknown): boolean {
  if (prev === next || isSameList(prev, next)) return true;
  const before = ownText(prev);
  const after = ownText(next);
  if (before === null || after === null) return before === after;
  return before.length === after.length && before.every((text, at) => text === after[at]);
}

/** Whether two lists have the same strings and numbers, one by one. */
function isSameList(prev: unknown, next: unknown): boolean {
  if (!Array.isArray(prev) || !Array.isArray(next) || prev.length !== next.length) return false;
  for (let at = 0; at < next.length; at += 1) {
    if (prev[at] !== next[at] || typeof next[at] === "object") return false;
  }
  return true;
}

/** What React makes a string of: not `null`, a boolean or an empty string. */
export function isDrawn(child: unknown): child is string | number | bigint {
  const kind = typeof child;
  return (kind === "string" && child !== "") || kind === "number" || kind === "bigint";
}
