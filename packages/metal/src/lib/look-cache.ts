/**
 * What nodes look like, as the text their heads say it in, kept by what
 * their props say: a wall of cards has thousands of views and a handful of
 * looks, and a `style` written inline is a new object for each. Finding a
 * look again costs a compare of its few keys, a tenth of writing it, and
 * nodes that look the same share one string.
 *
 * A kept look is a copy of the keys and values it was written from, never
 * the app's own objects, which it may change between two mounts. Only plain
 * values are kept so: a look with a list or an object in it is written each
 * time.
 */

/** Looks kept, the oldest replaced first: a screen's worth, few enough to go through on a miss. */
const KEPT = 32;

/** Any handler: which one is never sent, only that there is one. */
const HANDLER = Symbol("handler");

interface Look {
  /** Its props but `style`, then its style's, as they were enumerated. */
  keys: string[];
  values: unknown[];
  styleKeys: string[];
  styleValues: unknown[];
  text: string;
  /** Where the look that came after it last time is kept: a list's items repeat theirs in order. */
  next: number;
}

type Values = Record<string, unknown>;

export class LookCache<Props extends object> {
  private looks: Look[] = [];
  private oldest = 0;
  private last: Look | null = null;

  /** `write` answers a look's text, from the props alone. */
  constructor(private readonly write: (props: Props) => string) {}

  /** What `props` look like, `style` being the style in them. */
  text(props: Props, style: object | undefined): string {
    const last = this.last;
    if (last !== null) {
      const next = this.looks[last.next];
      if (next !== undefined && isLook(next, props, style)) {
        this.last = next;
        return next.text;
      }
    }
    for (let at = 0; at < this.looks.length; at += 1) {
      const look = this.looks[at] as Look;
      if (!isLook(look, props, style)) continue;
      if (last !== null) last.next = at;
      this.last = look;
      return look.text;
    }
    const text = this.write(props);
    const look = lookOf(props, style, text);
    if (look === null) return text;
    if (last !== null) last.next = this.oldest;
    this.looks[this.oldest] = look;
    this.oldest = (this.oldest + 1) % KEPT;
    this.last = look;
    return text;
  }

  /** The host is told something else from now on: every look is written again. */
  clear(): void {
    this.looks = [];
    this.oldest = 0;
    this.last = null;
  }
}

/** Props that say nothing of the look: a node's children, and what only the driver reads. */
function isSaid(key: string): boolean {
  return key !== "children" && key !== "style" && key !== "testID" && key !== "ref";
}

function isLook(look: Look, props: object, style: object | undefined): boolean {
  const { keys, values, styleKeys, styleValues } = look;
  let count = 0;
  if (style) {
    for (const key in style) {
      if (styleKeys[count] !== key || styleValues[count] !== (style as Values)[key]) return false;
      count += 1;
    }
  }
  if (count !== styleKeys.length) return false;
  count = 0;
  for (const key in props) {
    if (!isSaid(key)) continue;
    const value = (props as Values)[key];
    if (keys[count] !== key) return false;
    if (values[count] !== (typeof value === "function" ? HANDLER : value)) return false;
    count += 1;
  }
  return count === keys.length;
}

/** The look to keep, or null when it has more in it than plain values, or is one node's own. */
function lookOf(props: object, style: object | undefined, text: string): Look | null {
  const look: Look = { keys: [], values: [], styleKeys: [], styleValues: [], text, next: 0 };
  for (const key in style) {
    const value = (style as Values)[key];
    if (typeof value === "object" && value !== null) return null;
    look.styleKeys.push(key);
    look.styleValues.push(value);
  }
  for (const key in props) {
    if (!isSaid(key)) continue;
    const value = (props as Values)[key];
    if ((typeof value === "object" && value !== null) || OWN.has(key)) return null;
    look.keys.push(key);
    look.values.push(typeof value === "function" ? HANDLER : value);
  }
  return look;
}

/** Props whose value is most often one node's own: keeping it would push out a look that repeats. */
const OWN: ReadonlySet<string> = new Set(["nativeID", "accessibilityLabel"]);
