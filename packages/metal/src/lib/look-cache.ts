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

export interface Look {
  /** Its props but `style`, then its style's, as they were enumerated. */
  keys: string[];
  values: unknown[];
  styleKeys: string[];
  styleValues: unknown[];
  text: string;
  /** Whether it has a handler, so that an event can name the node. */
  isHeard: boolean;
  /** Whether another node had it since: its text is worth keeping as bytes. */
  isRepeated: boolean;
  /** Its text as the bytes that follow a node's id (`sent-tree.ts`), once asked for. */
  block: Uint8Array | null;
  /** Where the look that came after it is kept, and another that did: a list's items repeat theirs in order. */
  next: number;
  other: number;
}

type Values = Record<string, unknown>;

export class LookCache<Props extends object> {
  private looks: Look[] = [];
  private oldest = 0;
  private last: Look | null = null;

  /** `write` answers a look's text, from the props alone. */
  constructor(private readonly write: (props: Props) => string) {}

  /** What `props` look like, `style` being the style in them. */
  find(props: Props, style: object | undefined): Look {
    const last = this.last;
    const looks = this.looks;
    if (last !== null) {
      const next = looks[last.next];
      if (next !== undefined && isLook(next, props, style)) return this.again(next);
      const other = looks[last.other];
      if (other !== undefined && other !== next && isLook(other, props, style)) {
        return this.again(other);
      }
    }
    for (let at = 0; at < looks.length; at += 1) {
      const look = looks[at] as Look;
      if (!isLook(look, props, style)) continue;
      follow(last, at);
      return this.again(look);
    }
    const look = lookOf(props, style, this.write(props));
    if (!isKept(look)) return look;
    follow(last, this.oldest);
    looks[this.oldest] = look;
    this.oldest = (this.oldest + 1) % KEPT;
    this.last = look;
    return look;
  }

  private again(look: Look): Look {
    look.isRepeated = true;
    this.last = look;
    return look;
  }

  /** The host is told something else from now on: every look is written again. */
  clear(): void {
    this.looks = [];
    this.oldest = 0;
    this.last = null;
  }
}

/** The look kept at `next` came after `last`. */
function follow(last: Look | null, next: number): void {
  if (last === null) return;
  last.other = last.next;
  last.next = next;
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
    // The expected key first: most props are the look's, in its order.
    if (keys[count] !== key) {
      if (isSaid(key)) return false;
      continue;
    }
    const value = (props as Values)[key];
    if (values[count] !== (typeof value === "function" ? HANDLER : value)) return false;
    count += 1;
  }
  return count === keys.length;
}

function lookOf(props: object, style: object | undefined, text: string): Look {
  const look: Look = {
    keys: [],
    values: [],
    styleKeys: [],
    styleValues: [],
    text,
    isHeard: false,
    isRepeated: false,
    block: null,
    next: 0,
    other: 0,
  };
  for (const key in style) {
    look.styleKeys.push(key);
    look.styleValues.push((style as Values)[key]);
  }
  for (const key in props) {
    if (!isSaid(key)) continue;
    const value = (props as Values)[key];
    if (typeof value === "function") look.isHeard = true;
    look.keys.push(key);
    look.values.push(typeof value === "function" ? HANDLER : value);
  }
  return look;
}

/** Whether a look is kept: one of plain values only, that another node may have. */
function isKept(look: Look): boolean {
  return (
    look.styleValues.every(isPlain) &&
    look.values.every(isPlain) &&
    !look.keys.some((key) => OWN.has(key))
  );
}

function isPlain(value: unknown): boolean {
  return typeof value !== "object" || value === null;
}

/** Props whose value is most often one node's own: keeping it would push out a look that repeats. */
const OWN: ReadonlySet<string> = new Set(["nativeID", "accessibilityLabel"]);
