// conventions: >300 lines — one state machine; split when next touched
/**
 * Keep a host's tree in step with the committed instances. A host that
 * speaks the patch protocol (it says so with a `protocol` event) gets the
 * whole tree once, with an id on every node, and after that only what each
 * commit changed (`{"patch":[…]}`, crates/mirin-metal `patch/`); any other
 * host, or transport, gets the whole tree on every commit, as before.
 * Events come back by node id and are looked up in `nodes`.
 */

import type { TextProps, TextStyle, ViewProps } from "../types.ts";
import { type CommitLog, takeLog } from "./commit-log.ts";
import type { FieldTexts } from "./field-texts.ts";
import type {
  Container,
  HostInstance,
  HostNode,
  HostParent,
  InputInstance,
  ViewInstance,
} from "./instances.ts";
import { LookCache } from "./look-cache.ts";
import { longestIncreasing } from "./order.ts";
import { type HeadOptions, headJson, textLookJson, wordsJson } from "./serialize.ts";
import { viewLookJson } from "./view-props.ts";

/** The patch protocol this driver speaks (crates/mirin-metal `PATCH_PROTOCOL`). */
export const PATCH_PROTOCOL = 1;

/** React's moves in one view, at most, sent as it made them (each is one move). */
const FEWEST_FROM = 2;

/** Every whole tree sent, and every patch, has a number of its own, whichever root sent it (`HostNode.held`, `fresh`). */
let linesSent = 0;

/** What a host's `protocol` line says it does, besides patches. */
export interface HostSays {
  /** It takes a field's `baseHash` and carries typing onto a value written meanwhile. */
  rebase?: boolean;
  /** It takes a `selection` with the hash of the text it was made in. */
  selectionHash?: boolean;
  /** It reports scroll offsets (`onScroll`) and takes `scrollTo` and `scrollIntoView`. */
  scroll?: boolean;
  /** It says when an image cannot be drawn (`onError`). */
  imageError?: boolean;
  /** It takes `focus` and `blur` lines (`ViewHandle.focus()`). */
  focusCommands?: boolean;
  /** It takes a field's `edit` lines (`TextInputHandle.edit`). */
  fieldEdits?: boolean;
  /** It sends focus events (`onFocusChange`). */
  focusEvents?: boolean;
  /** It takes a screen reader's steps of a value (`onAccessibilityAction`). */
  accessRoles?: boolean;
  /** It supports native read-only fields, including text selection. */
  readOnly?: boolean;
  /** It takes a view's `pressOnRelease`. */
  pressOnRelease?: boolean;
  /** It takes a view's `passRightPress`. */
  passRightPress?: boolean;
  /** It shows a view's `cursor`. */
  cursor?: boolean;
  /** It takes a field's `onContextMenu`. */
  fieldMenus?: boolean;
}

/** What a line asked of the host needs it to take: scrolls, or the keyboard moved. */
export type CommandKind = "scroll" | "focus" | "edit";

export class TreeSync {
  /** What the host holds that can hear an event, by `InstanceBase.id`. */
  private readonly nodes = new Map<number, HostInstance>();
  /** The number of the last whole tree sent: each node in it, or put in it since, has it. */
  private tree = 0;
  /** The number of the line being written, or last sent. */
  private line = 0;
  private readonly views = new LookCache<ViewProps>((props) =>
    viewLookJson(props, this.says(false, true)),
  );
  /** The fields of the tree being sent, by id. */
  private readonly fieldsSent = new Set<string>();
  private readonly texts = new LookCache<TextProps>(textLookJson);
  private patching = false;
  /** The host takes a field's `baseHash` (its `protocol` line says `rebase`). */
  private stamps = false;
  /** The host takes a `selection`'s `textHash` (its `protocol` line says `selectionHash`). */
  private stampsSelections = false;
  /** The host reports scroll offsets and takes scroll commands (its `protocol` line says `scroll`). */
  private scrolls = false;
  /** Commands asked for while the first tree is held: they go after it. */
  private held: Array<{ line: string; kind: CommandKind }> = [];
  /** The host takes focus and blur lines (its `protocol` line says `focusCommands`). */
  private focuses = false;
  /** The host takes a field's edit lines (its `protocol` line says `fieldEdits`). */
  private edits = false;
  /** The host sends focus events (its `protocol` line says `focusEvents`). */
  private focusEvents = false;
  /** The host takes a screen reader's steps (its `protocol` line says `accessRoles`). */
  private accessActions = false;
  private readOnly = false;
  /** The host takes `pressOnRelease` and `passRightPress` (its `protocol` line says each). */
  private pressOnRelease = false;
  private passRightPress = false;
  /** The host shows a view's `cursor` (its `protocol` line says so). */
  private cursor = false;
  /** The host takes a field's `onContextMenu` (its `protocol` line says `fieldMenus`). */
  private fieldMenus = false;
  /** The host tells of images it cannot draw (its `protocol` line says `imageError`). */
  private imageErrors = false;
  /** The next send is the whole tree (the first, after a resync, a new root). */
  private wholeNext = true;
  private root: HostInstance | null = null;
  /** The newest whole tree, while it is what the host holds. */
  private last: string | null = null;
  /**
   * Nothing is sent until the host says which protocol it takes
   * (`lib/handshake.ts`): commits until then are held, and the tree goes
   * out once, when it says or when it is taken to never say.
   */
  private waiting: boolean;

  constructor(
    private readonly container: Container,
    private readonly send: (line: string) => void,
    private readonly fields: FieldTexts,
    options: { awaitHost?: boolean } = {},
  ) {
    this.waiting = options.awaitHost === true;
  }

  /**
   * The host applies patches of `version`: send the whole tree with every id
   * now, patches after. What else its `protocol` line says (`says`) decides
   * what it is told: one that says `rebase`, which text each field's value
   * was set over, from the next value set; one that says `selectionHash`,
   * which text each `selection` was made in; one that says `scroll`, which
   * views listen to their offset, and it takes scroll commands; one that
   * says `imageError`, which images listen for their failure.
   */
  hostPatches(version: number, says: HostSays = {}): void {
    const waited = this.waiting;
    this.waiting = false;
    this.stamps = says.rebase === true;
    this.stampsSelections = says.selectionHash === true;
    const scrolls = says.scroll === true;
    const imageErrors = says.imageError === true;
    const focusEvents = says.focusEvents === true;
    const accessActions = says.accessRoles === true;
    const readOnly = says.readOnly === true;
    const pressOnRelease = says.pressOnRelease === true;
    const passRightPress = says.passRightPress === true;
    const cursor = says.cursor === true;
    const fieldMenus = says.fieldMenus === true;
    this.focuses = says.focusCommands === true;
    this.edits = says.fieldEdits === true;
    if (
      this.scrolls !== scrolls ||
      this.imageErrors !== imageErrors ||
      this.focusEvents !== focusEvents ||
      this.accessActions !== accessActions ||
      this.readOnly !== readOnly ||
      this.pressOnRelease !== pressOnRelease ||
      this.passRightPress !== passRightPress ||
      this.cursor !== cursor ||
      this.fieldMenus !== fieldMenus
    ) {
      this.scrolls = scrolls;
      this.imageErrors = imageErrors;
      this.focusEvents = focusEvents;
      this.accessActions = accessActions;
      this.readOnly = readOnly;
      this.pressOnRelease = pressOnRelease;
      this.passRightPress = passRightPress;
      this.cursor = cursor;
      this.fieldMenus = fieldMenus;
      // Looks written for a host that was not told of `onScroll` are not
      // this one's, and a tree already sent said nothing of either handler:
      // it goes again when nothing below sends it.
      this.views.clear();
      if (!waited && (version !== PATCH_PROTOCOL || this.patching)) this.resync();
    }
    if (version !== PATCH_PROTOCOL || this.patching) {
      if (waited) this.resync();
      return;
    }
    this.patching = true;
    this.resync();
  }

  /** The host said nothing in time: it takes whole trees; send the one held, if any. */
  hostSilent(): void {
    if (!this.waiting) return;
    this.waiting = false;
    this.resync();
  }

  /**
   * A line asking the host to scroll (`{"scrollTo":…}`, `{"scrollIntoView":…}`)
   * for `node`: after the tree that has the node, and only to a host
   * that takes it. A node the host does not hold is not asked for.
   */
  command(node: HostInstance, line: string, kind: CommandKind = "scroll"): void {
    if (this.waiting) {
      this.held.push({ line, kind });
      return;
    }
    if (this.takes(kind) && this.holds(node)) this.send(line);
  }

  /** Whether the host takes a line of `kind`. */
  private takes(kind: CommandKind): boolean {
    if (kind === "edit") return this.edits;
    return kind === "scroll" ? this.scrolls : this.focuses;
  }

  /** How heads are written for this host. */
  private says(root: boolean, ids: boolean): HeadOptions {
    return {
      ids,
      root,
      scrolls: this.scrolls,
      imageErrors: this.imageErrors,
      focusEvents: this.focusEvents,
      accessActions: this.accessActions,
      readOnly: this.readOnly,
      pressOnRelease: this.pressOnRelease,
      passRightPress: this.passRightPress,
      cursor: this.cursor,
      fieldMenus: this.fieldMenus,
    };
  }

  /** Send the whole tree now (the host asked: a patch didn't apply). */
  resync(): void {
    this.wholeNext = true;
    const root = rootOf(this.container);
    if (root) this.sendWhole(root);
  }

  /** After a commit: send what it changed. */
  commit(): void {
    const log = takeLog();
    // Held for the host's word: the whole tree goes then, whatever this changed.
    if (this.waiting) return;
    const root = rootOf(this.container);
    if (!root) return;
    if (!this.patching || this.wholeNext || root !== this.root) {
      this.sendWhole(root);
      return;
    }
    // Worked out again when asked, from the instances: a check that it is
    // what the patches built (the tests do) must not read a cached copy.
    this.last = null;
    const line = this.patchLine(log);
    if (line === null) this.sendWhole(root);
    else if (line) this.send(line);
  }

  /** The mounted instance behind a node id, for its event; a view with no handler has none to answer. */
  instance(id: string): HostInstance | undefined {
    return this.nodes.get(Number(id));
  }

  /** The whole tree as the host now has it. */
  lastTree(): string | null {
    if (this.last === null && this.root) this.last = this.wholeJson(this.root, null);
    return this.last;
  }

  /** The node id of the last view or field with `testID`, in document order. */
  nodeId(testID: string): string | undefined {
    let found: string | undefined;
    const visit = (node: HostNode): void => {
      if (node.kind === "raw") return;
      if ((node.kind === "view" || node.kind === "input") && node.props.testID === testID) {
        found = node.key;
      }
      for (const child of node.children) visit(child);
    };
    if (this.root) visit(this.root);
    return found;
  }

  private sendWhole(root: HostInstance): void {
    this.root = root;
    this.wholeNext = false;
    this.nodes.clear();
    linesSent += 1;
    this.tree = linesSent;
    this.line = linesSent;
    this.fieldsSent.clear();
    let json: string;
    if (this.patching) {
      json = this.sentJson(root, null);
      // Worked out again when asked: a check against it must not read what the looks kept.
      this.last = null;
    } else {
      this.hold(root);
      json = this.wholeJson(root, null);
      this.last = json;
    }
    this.fields.keep(this.fieldsSent);
    this.send(json);
    // What was asked of the tree before it could go.
    const held = this.held;
    this.held = [];
    for (const { line, kind } of held) if (this.takes(kind)) this.send(line);
  }

  /** A host that takes no patches has `node` and its subtree from the line being written on. */
  private hold(node: HostNode): void {
    node.held = this.tree;
    if (node.kind === "raw") return;
    this.nodes.set(node.id, node);
    // Before its head is written: that says which text its value was set over.
    if (node.kind === "input") this.followField(node);
    for (const child of node.children) this.hold(child);
  }

  /** A node and its subtree as JSON, every head written anew; what is sent to a host that takes no patches. */
  private wholeJson(node: HostNode, parent: HostInstance | null): string {
    const head = headJson(node, parent, this.says(node === this.root, this.patching));
    if (node.kind !== "view") return head;
    const children = node.children.map((child) => this.wholeJson(child, node));
    return `${head.slice(0, -1)},"children":[${children.join(",")}]}`;
  }

  /** A node and its subtree as JSON for a host that takes patches, which has it from now on. */
  private sentJson(node: HostNode, parent: HostInstance | null): string {
    node.held = this.tree;
    if (node.kind === "input") this.followField(node);
    this.look(node, parent);
    if (node.kind !== "view") return this.sentHead(node);
    node.fresh = this.line;
    let children = "";
    for (const child of node.children) {
      const json = this.sentJson(child, node);
      children = children === "" ? json : `${children},${json}`;
    }
    const fill = node === this.root ? ROOT_FILL : "";
    return `${VIEW}${node.key}"${node.wire}${fill}},"children":[${children}]}`;
  }

  /** Bring what `node` was last sent as up to date; whether that changed. */
  private look(node: HostNode, parent: HostInstance | null): boolean {
    let wire: string;
    let hasNewWords = false;
    switch (node.kind) {
      case "view": {
        const look = this.views.find(node.props, node.props.style);
        if (look.isHeard) this.nodes.set(node.id, node);
        wire = look.text;
        break;
      }
      case "text":
      case "raw": {
        // A string placed directly in a view is drawn in the view's `textStyle`.
        const props = node.kind === "text" ? node.props : { style: textStyleOf(parent) };
        wire = this.texts.find(props, props.style).text;
        const words = wordsJson(node);
        hasNewWords = words !== node.words;
        node.words = words;
        break;
      }
      default:
        this.nodes.set(node.id, node);
        wire = headJson(node, parent, this.says(node === this.root, true));
    }
    if (wire === node.wire) return hasNewWords;
    node.wire = wire;
    return true;
  }

  /** A node's head from what `look` kept of it. */
  private sentHead(node: HostNode): string {
    if (node.kind === "view") {
      return `${VIEW}${node.key}"${node.wire}${node === this.root ? ROOT_FILL : ""}}}`;
    }
    if (node.kind === "text" || node.kind === "raw") {
      return `${TEXT}${node.key}"${node.wire}},"children":[${node.words}]}`;
    }
    return node.wire ?? "{}";
  }

  /** The commit as a patch line; "" when it changed nothing sent; null when only a whole tree says it. */
  private patchLine(log: CommitLog): string | null {
    const ops: string[] = [];
    // Prop and text updates never insert children. Avoid the move index and
    // both membership sets in this common case (selection, typing, grid rows).
    if (log.mutations.length === 0) return this.finishPatch(log, ops);
    linesSent += 1;
    this.line = linesSent;
    const reordered = this.reordered(log);
    for (const mutation of log.mutations) {
      const parent = mutation.parent;
      // The root's container itself changed: only a whole tree says that.
      if (parent.kind === "root") return null;
      // A `<Text>`'s strings are its text; inputs, icons and images have no children.
      if (parent.kind === "text") log.dirty.add(parent);
      // A parent the host doesn't hold is gone, or new with its children in its insert.
      if (parent.kind !== "view" || !this.holds(parent) || this.isFresh(parent)) continue;
      const { child } = mutation;
      if (mutation.kind === "remove") {
        if (!this.holds(child)) continue;
        ops.push(`{"op":"remove","id":"${child.key}"}`);
        this.forget(child);
        continue;
      }
      // A view whose children moved: its new order goes once, below.
      if (reordered.has(parent)) continue;
      // Ids are digits, or "r" and digits: nothing in them to escape.
      const parentId = `"${parent.key}"`;
      const { before } = mutation;
      if (before && !this.holds(before)) return null;
      const where = before ? `,"before":"${before.key}"` : "";
      if (this.holds(child)) {
        ops.push(`{"op":"move","id":"${child.key}","parent":${parentId}${where}}`);
      } else {
        const node = this.sentJson(child, parent);
        ops.push(`{"op":"insert","parent":${parentId}${where},"node":${node}}`);
      }
    }
    for (const parent of reordered) {
      if (!this.reorder(parent, log.before.get(parent), ops)) return null;
    }
    return this.finishPatch(log, ops);
  }

  /** Only changed heads go out, excluding nodes sent in full by an insert. */
  private finishPatch(log: CommitLog, ops: string[]): string | null {
    for (const node of log.dirty) {
      // On a legacy host the fallback changes the node type. A set op
      // cannot replace an input with text or restore an editable field.
      if (
        !this.readOnly &&
        node.kind === "input" &&
        this.fields.readOnly(node.key) !== (node.props.readOnly === true)
      )
        return null;
      this.setOp(node, ops);
      // A view's strings are drawn in its `textStyle`.
      if (node.kind === "view") {
        for (const child of node.children) if (child.kind === "raw") this.setOp(child, ops);
      }
    }
    return ops.length > 0 ? `{"patch":[${listed(ops)}]}` : "";
  }

  /**
   * The views the host holds whose children React moved in this commit, more
   * than `FEWEST_FROM` of them: a move or two goes as React made it.
   */
  private reordered(log: CommitLog): Set<ViewInstance> {
    const moves = new Map<ViewInstance, number>();
    // A commit's moves come a view at a time: counted in a run, added up per view.
    let view: ViewInstance | null = null;
    let count = 0;
    for (const mutation of log.mutations) {
      const parent: HostParent = mutation.parent;
      if (mutation.kind !== "place" || parent.kind !== "view" || !this.holds(mutation.child)) {
        continue;
      }
      if (parent !== view) {
        if (view) moves.set(view, (moves.get(view) ?? 0) + count);
        view = parent;
        count = 0;
      }
      count += 1;
    }
    if (view) moves.set(view, (moves.get(view) ?? 0) + count);
    const views = new Set<ViewInstance>();
    for (const [each, moved] of moves) if (moved > FEWEST_FROM) views.add(each);
    return views;
  }

  /**
   * A view's children in their new order, from the order the host holds
   * (`before`, less what this commit removed), in the fewest moves: those on
   * a longest run already in order stay (`lib/order.ts`), each other one
   * moves (a new one goes in) at the end, when no child that stays follows
   * it, or else before the child that follows it now. React moves every row
   * between two it swaps; this sends two. False when a held child came from
   * another parent (React never moves one there).
   */
  private reorder(parent: ViewInstance, before: HostNode[] | undefined, ops: string[]): boolean {
    if (!this.holds(parent) || this.isFresh(parent)) return true;
    if (!before) return false;
    for (let slot = 0; slot < before.length; slot += 1) (before[slot] as HostNode).slot = slot;
    const children = parent.children;
    const count = children.length;
    // Which children the host holds (the others are new), by index.
    const held = new Uint8Array(count);
    const order = new Int32Array(count);
    let heldCount = 0;
    for (let index = 0; index < count; index += 1) {
      const node = children[index] as HostNode;
      if (!this.holds(node)) continue;
      // Where it was among the children the host holds; not there, it came from elsewhere.
      if (before[node.slot] !== node) return false;
      held[index] = 1;
      order[heldCount] = node.slot;
      heldCount += 1;
    }
    const kept = longestIncreasing(order.subarray(0, heldCount), before.length);
    const stays = (index: number): boolean =>
      held[index] === 1 && kept[(children[index] as HostNode).slot] === 1;
    const parentId = `"${parent.key}"`;
    const place = (index: number, next: HostNode | null): void => {
      const node = children[index] as HostNode;
      const where = next ? `,"before":"${next.key}"` : "";
      if (held[index] === 1) {
        ops.push(`{"op":"move","id":"${node.key}","parent":${parentId}${where}}`);
      } else {
        const json = this.sentJson(node, parent);
        ops.push(`{"op":"insert","parent":${parentId}${where},"node":${json}}`);
      }
    };
    // Those after the last that stays go to the end, in order; the others
    // before the child that follows them, last to first.
    let last = count - 1;
    while (last >= 0 && !stays(last)) last -= 1;
    for (let index = last + 1; index < count; index += 1) place(index, null);
    for (let index = last - 1; index >= 0; index -= 1) {
      if (!stays(index)) place(index, children[index + 1] as HostNode);
    }
    return true;
  }

  /** A `set` op when the node's head is not what the host has. */
  private setOp(node: HostNode, ops: string[]): void {
    if (!this.holds(node)) return;
    const parent = node.parent && node.parent.kind !== "root" ? node.parent : null;
    if (node.kind === "input") this.followField(node);
    if (!this.look(node, parent)) return;
    ops.push(`{"op":"set","id":"${node.key}","node":${this.sentHead(node)}}`);
  }

  /** A subtree the host no longer holds. */
  private forget(node: HostNode): void {
    node.held = 0;
    if (node.kind === "raw") return;
    if (node.kind !== "text") this.nodes.delete(node.id);
    if (node.kind === "input") this.fields.forget(node.key);
    for (const child of node.children) this.forget(child);
  }

  /**
   * A field goes out: what it now holds, which text its value was set over
   * and which its selection was made in.
   */
  private followField(node: InputInstance): void {
    const { value, valueRevision, selection, readOnly } = node.props;
    this.fieldsSent.add(node.key);
    node.base = this.fields.field(node.key, value, valueRevision, this.stamps, readOnly === true);
    node.selectedIn = this.stampsSelections ? this.fields.selected(node.key, selection) : undefined;
  }

  /** Whether the line being written puts `node` in, children and all. */
  private isFresh(node: ViewInstance): boolean {
    return node.fresh === this.line;
  }

  private holds(node: HostNode): boolean {
    return node.held === this.tree;
  }
}

const VIEW = '{"type":"view","props":{"id":"';
const TEXT = '{"type":"text","props":{"id":"';
/** The root has no flex parent to grow into; it always fills the window. */
const ROOT_FILL = ',"fill":true';

function textStyleOf(parent: HostInstance | null): TextStyle | undefined {
  return parent?.kind === "view" ? parent.props.textStyle : undefined;
}

/** The mounted root: the container's first host instance. */
/**
 * How many roots each container had when it was last warned of: a warning
 * is said once for each count, not on every commit.
 */
const warnedRoots = new WeakMap<Container, number>();

/**
 * The tree's root: the container's first instance. A host draws one tree,
 * so any root after it is not drawn; that is said once (`console.warn`,
 * with the count) whenever the count of roots changes past one, instead of
 * the other roots going without a word (a lock screen's second root, its
 * Glance, was never drawn and nothing said why). Wrap them in one `<View>`.
 */
export function rootOf(container: Container): HostInstance | null {
  let first: HostInstance | null = null;
  let roots = 0;
  for (const child of container.children) {
    if (child.kind === "raw") continue;
    first ??= child;
    roots += 1;
  }
  if (roots > 1 && warnedRoots.get(container) !== roots) {
    console.warn(
      `@mirinjs/metal: render() was given ${roots} root elements; only the first is drawn. Wrap them in one <View>.`,
    );
  }
  warnedRoots.set(container, roots);
  return first;
}

/** `ops` as a list's insides. Added up, not joined: a join copies a whole subtree's text once more. */
function listed(ops: string[]): string {
  let list = ops[0] ?? "";
  for (let at = 1; at < ops.length; at += 1) list += `,${ops[at]}`;
  return list;
}
