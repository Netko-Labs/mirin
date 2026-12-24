/** Internal host-instance tree the reconciler mutates between commits. */

import type {
  DotsProps,
  EmbedHandle,
  EmbedProps,
  FieldEditCommand,
  FocusOptions,
  ImageProps,
  SvgProps,
  TextGridProps,
  TextInputHandle,
  TextInputProps,
  TextProps,
  ViewHandle,
  ViewProps,
} from "../types.ts";
import type { PropCounts } from "./commit-log.ts";
import type { CommandKind } from "./tree-sync.ts";

/** What every host instance has: its identity, where it is, and its last head sent. */
interface InstanceBase extends PropCounts {
  /** Stable per-mount identity; keys events across the boundary. */
  id: number;
  /** The id as the tree and its events spell it (`String(id)`), made once. */
  key: string;
  children: HostNode[];
  /** The instance or container it is attached to; null while detached. */
  parent: HostParent | null;
  /**
   * What a patching host was last sent of it: a view's or a text's look
   * (`lib/look-cache.ts`), any other's head (`lib/serialize.ts`).
   */
  wire: string | undefined;
  /** Which whole tree sent has it, by number (`lib/tree-sync.ts`); 0 when none does. */
  held: number;
  /** Where it was in its parent's children before a reorder (`lib/tree-sync.ts`); -1 until one. */
  slot: number;
}

export interface ViewInstance extends InstanceBase {
  kind: "view";
  props: ViewProps;
  /** The line it went to the host in, by number (`lib/tree-sync.ts`): its children went with it. */
  fresh: number;
}

export interface TextInstance extends InstanceBase {
  kind: "text";
  props: TextProps;
  /** Its strings as a patching host was last sent them. */
  words: string | undefined;
}

export interface InputInstance extends InstanceBase {
  kind: "input";
  props: TextInputProps;
  /**
   * The hash of the text the app set its `value` over (`lib/field-texts.ts`),
   * sent as `baseHash` to a host that takes it.
   */
  base?: number;
  /**
   * The hash of the text the app made its `selection` in, sent as the
   * selection's `textHash` to a host that takes it.
   */
  selectedIn?: number;
}

/** A raw string/number child, e.g. the text inside `<Text>`. */
export interface RawTextInstance {
  kind: "raw";
  text: string;
  /** Its id as a text node of its own, when placed directly in a view ("r1", "r2", …). */
  key: string;
  parent: HostParent | null;
  wire: string | undefined;
  words: string | undefined;
  held: number;
  slot: number;
}

export interface SvgInstance extends InstanceBase {
  kind: "svg";
  props: SvgProps;
}

export interface DotsInstance extends InstanceBase {
  kind: "dots";
  props: DotsProps;
}

export interface TextGridInstance extends InstanceBase {
  kind: "textgrid";
  props: TextGridProps;
}

export interface EmbedInstance extends InstanceBase {
  kind: "embed";
  props: EmbedProps;
}

export interface ImageInstance extends InstanceBase {
  kind: "image";
  props: ImageProps;
}

export type HostInstance =
  | ViewInstance
  | TextInstance
  | InputInstance
  | SvgInstance
  | ImageInstance
  | DotsInstance
  | TextGridInstance
  | EmbedInstance;
export type HostNode = HostInstance | RawTextInstance;
/** What a node is attached to: another instance, or a root's container (a portal's target is an instance). */
export type HostParent = HostInstance | Container;

export interface Container {
  kind: "root";
  children: HostNode[];
  /** Invoked after each commit; the renderer serializes and sends from here. */
  onCommit: () => void;
  /**
   * Sends the host a line for `node` (`ViewNode`, `InputNode`: a scroll,
   * the keyboard moved), after the tree that has it, to a host that takes
   * lines of `kind`.
   */
  command?: (node: HostInstance, line: string, kind: CommandKind) => void;
}

/** The line that moves the keyboard to node `id`, or back to the window from it. */
function focusLine(id: string, options: FocusOptions | undefined): string {
  const visible = options?.visible;
  return JSON.stringify({
    focus: typeof visible === "boolean" ? { id, visible } : { id },
  });
}

function blurLine(id: string): string {
  return JSON.stringify({ blur: { id } });
}

function editLine(id: string, command: FieldEditCommand): string {
  return JSON.stringify({ edit: { id, command } });
}

/** Ask the host, through the root `node` is mounted in. */
function ask(node: HostInstance, line: string, kind: CommandKind): void {
  let parent: HostParent | null = node.parent;
  while (parent && parent.kind !== "root") parent = parent.parent;
  parent?.command?.(node, line, kind);
}

/**
 * A mounted `<View>`: what its `ref` holds. It is the instance itself (a
 * `createPortal` target, as ever) with a `ViewHandle`'s methods, which ask
 * the host through the root it is mounted in.
 */
export class ViewNode implements ViewInstance, ViewHandle {
  readonly kind = "view";
  key: string;
  children: HostNode[] = [];
  parent: HostParent | null = null;
  slot = -1;
  propCount = -1;
  styleCount = -1;
  wire: string | undefined = undefined;
  held = 0;
  fresh = 0;

  constructor(
    public id: number,
    public props: ViewProps,
  ) {
    this.key = String(id);
  }

  scrollTo(offset: { x?: number; y?: number }): void {
    const at = (value: number | undefined): number | undefined =>
      typeof value === "number" && Number.isFinite(value) ? Math.max(0, value) : undefined;
    const [x, y] = [at(offset.x), at(offset.y)];
    if (x === undefined && y === undefined) return;
    ask(this, JSON.stringify({ scrollTo: { id: this.key, x, y } }), "scroll");
  }

  scrollToEnd(): void {
    // Past any content: the view stops at its end.
    const overflow = this.props.style?.overflow;
    this.scrollTo(overflow === "scroll-x" ? { x: END } : { y: END });
  }

  scrollIntoView(): void {
    ask(this, JSON.stringify({ scrollIntoView: { id: this.key } }), "scroll");
  }

  focus(options?: FocusOptions): void {
    ask(this, focusLine(this.key, options), "focus");
  }

  blur(): void {
    ask(this, blurLine(this.key), "focus");
  }
}

/** A mounted `<Text>`. */
export class TextNode implements TextInstance {
  readonly kind = "text";
  key: string;
  children: HostNode[] = [];
  parent: HostParent | null = null;
  slot = -1;
  propCount = -1;
  styleCount = -1;
  wire: string | undefined = undefined;
  words: string | undefined = undefined;
  held = 0;

  constructor(
    public id: number,
    public props: TextProps,
  ) {
    this.key = String(id);
  }
}

/** A mounted `<TextInput>`: what its `ref` holds (`TextInputHandle`). */
export class InputNode implements InputInstance, TextInputHandle {
  readonly kind = "input";
  key: string;
  children: HostNode[] = [];
  parent: HostParent | null = null;
  slot = -1;
  propCount = -1;
  styleCount = -1;
  wire: string | undefined = undefined;
  held = 0;
  base?: number;
  selectedIn?: number;

  constructor(
    public id: number,
    public props: TextInputProps,
  ) {
    this.key = String(id);
  }

  focus(options?: FocusOptions): void {
    ask(this, focusLine(this.key, options), "focus");
  }

  blur(): void {
    ask(this, blurLine(this.key), "focus");
  }

  edit(command: FieldEditCommand): void {
    ask(this, editLine(this.key, command), "edit");
  }
}

/** A mounted `<Embed>`: what its `ref` holds (`EmbedHandle`). */
export class EmbedNode implements EmbedInstance, EmbedHandle {
  readonly kind = "embed";
  key: string;
  children: HostNode[] = [];
  parent: HostParent | null = null;
  slot = -1;
  propCount = -1;
  styleCount = -1;
  wire: string | undefined = undefined;
  held = 0;

  constructor(
    public id: number,
    public props: EmbedProps,
  ) {
    this.key = String(id);
  }

  focus(): void {
    ask(this, focusLine(this.key, undefined), "focus");
  }

  blur(): void {
    ask(this, blurLine(this.key), "focus");
  }
}

/** An offset past the end of any content, for `scrollToEnd`. */
const END = 1e9;

/**
 * Where a child was last taken out of a list, and where one was last put
 * in. A commit's mutations mostly walk one list in order (rows removed one
 * after the other, rows inserted before the same sibling, a reorder), so the
 * next child is nearly always beside the last one: looking there first keeps
 * a commit of n mutations from searching the list n times.
 */
interface Hint {
  list: HostNode[] | null;
  index: number;
}
const taken: Hint = { list: null, index: 0 };
const put: Hint = { list: null, index: 0 };

function indexNear(list: HostNode[], node: HostNode, hint: Hint): number {
  if (hint.list === list) {
    const at = hint.index;
    if (list[at] === node) return at;
    if (list[at + 1] === node) return at + 1;
    if (at > 0 && list[at - 1] === node) return at - 1;
  }
  return list.indexOf(node);
}

/** Drop the hints (a commit is over; its lists may be gone). */
export function forgetHints(): void {
  taken.list = null;
  put.list = null;
}

export function removeNode(list: HostNode[], child: HostNode): void {
  const index = indexNear(list, child, taken);
  if (index >= 0) {
    list.splice(index, 1);
    taken.list = list;
    taken.index = index;
  }
}

/** Put `child` before `before`; `attached` says it is in the list already (a move). */
export function insertNodeBefore(
  list: HostNode[],
  child: HostNode,
  before: HostNode,
  attached: boolean,
): void {
  if (attached) removeNode(list, child);
  const index = indexNear(list, before, put);
  if (index >= 0) {
    list.splice(index, 0, child);
    put.list = list;
    put.index = index;
  } else {
    list.push(child);
  }
}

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
