/**
 * Keep a host's tree in step with the committed instances. A host that
 * speaks the patch protocol (it says so with a `protocol` event) gets the
 * whole tree once, with an id on every node, and after that only what each
 * commit changed (`{"patch":[…]}`, crates/mirin-metal `patch/`); any other
 * host, or transport, gets the whole tree on every commit, as before.
 * Events come back by node id and are looked up in `nodes`.
 */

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
import { longestIncreasing } from "./order.ts";
import { type HeadOptions, headJson } from "./serialize.ts";

/** The patch protocol this driver speaks (crates/mirin-metal `PATCH_PROTOCOL`). */
export const PATCH_PROTOCOL = 1;

/** React's moves in one view, at most, sent as it made them (each is one move). */
const FEWEST_FROM = 2;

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
  /** What the host holds, by id: each node sent and not removed since. */
  private readonly nodes = new Map<string, HostNode>();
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
      // Heads written for a host that was not told of `onScroll` are not
      // this one's, and a tree already sent said nothing of either handler:
      // it goes again when nothing below sends it.
      const root = rootOf(this.container);
      if (root) forgetHeads(root);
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
   * for node `id`: after the tree that has the node, and only to a host
   * that takes it. A node the host does not hold is not asked for.
   */
  command(id: string, line: string, kind: CommandKind = "scroll"): void {
    if (this.waiting) {
      this.held.push({ line, kind });
      return;
    }
    if (this.takes(kind) && this.nodes.has(id)) this.send(line);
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

  /** The mounted instance behind a node id, for its event. */
  instance(id: string): HostInstance | undefined {
    const node = this.nodes.get(id);
    return node && node.kind !== "raw" ? node : undefined;
  }

  /** The whole tree as the host now has it. */
  lastTree(): string | null {
    if (this.last === null && this.root) this.last = this.wholeJson(this.root, null, null);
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
    const fields = new Set<string>();
    const json = this.wholeJson(root, null, fields);
    this.fields.keep(fields);
    this.last = json;
    this.send(json);
    // What was asked of the tree before it could go.
    const held = this.held;
    this.held = [];
    for (const { line, kind } of held) if (this.takes(kind)) this.send(line);
  }

  /** A node and its subtree as JSON; with `fields`, also what the host now holds. */
  private wholeJson(
    node: HostNode,
    parent: HostInstance | null,
    fields: Set<string> | null,
  ): string {
    const root = node === this.root;
    // Before its head is written: the head says which text the value was set over.
    if (fields && node.kind === "input") {
      this.followField(node);
      fields.add(node.key);
    }
    // A view's or an input's head is its props and nothing else (the root's
    // also says it fills the window): one written from these very props is
    // still right. Only a tree that is sent reads it; `lastTree()` works
    // every head out again, so a check against it reads no kept copy.
    const kept = !root && (node.kind === "view" || node.kind === "input") ? node : null;
    const wire =
      fields && kept && kept.head !== undefined && kept.headProps === kept.props
        ? kept.head
        : headJson(node, parent, this.says(root, this.patching));
    if (fields) {
      if (kept) {
        kept.head = wire;
        kept.headProps = kept.props;
      }
      if (this.patching) node.wire = wire;
      this.nodes.set(node.key, node);
    }
    if (node.kind !== "view") return wire;
    const children = node.children.map((child) => this.wholeJson(child, node, fields));
    return `${wire.slice(0, -1)},"children":[${children.join(",")}]}`;
  }

  /** The commit as a patch line; "" when it changed nothing sent; null when only a whole tree says it. */
  private patchLine(log: CommitLog): string | null {
    const ops: string[] = [];
    // Prop and text updates never insert children. Avoid the move index and
    // both membership sets in this common case (selection, typing, grid rows).
    if (log.mutations.length === 0) return this.finishPatch(log, ops);
    const fresh = new Set<HostNode>();
    const reordered = this.reordered(log);
    for (const mutation of log.mutations) {
      const parent = mutation.parent;
      // The root's container itself changed: only a whole tree says that.
      if (parent.kind === "root") return null;
      // A `<Text>`'s strings are its text; inputs, icons and images have no children.
      if (parent.kind === "text") log.dirty.add(parent);
      // A parent the host doesn't hold is gone, or new with its children in its insert.
      if (parent.kind !== "view" || !this.holds(parent) || fresh.has(parent)) continue;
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
        const node = this.freshJson(child, parent, fresh);
        ops.push(`{"op":"insert","parent":${parentId}${where},"node":${node}}`);
      }
    }
    for (const parent of reordered) {
      if (!this.reorder(parent, log.before.get(parent), fresh, ops)) return null;
    }
    return this.finishPatch(log, ops, fresh);
  }

  /** Only changed heads go out, excluding nodes sent in full by an insert. */
  private finishPatch(log: CommitLog, ops: string[], fresh?: Set<HostNode>): string | null {
    for (const node of log.dirty) {
      // On a legacy host the fallback changes the node type. A set op
      // cannot replace an input with text or restore an editable field.
      if (
        !this.readOnly &&
        node.kind === "input" &&
        this.fields.readOnly(node.key) !== (node.props.readOnly === true)
      )
        return null;
      this.setOp(node, fresh, ops);
      // A view's strings are drawn in its `textStyle`.
      if (node.kind === "view") {
        for (const child of node.children) if (child.kind === "raw") this.setOp(child, fresh, ops);
      }
    }
    return ops.length > 0 ? `{"patch":[${ops.join(",")}]}` : "";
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
  private reorder(
    parent: ViewInstance,
    before: HostNode[] | undefined,
    fresh: Set<HostNode>,
    ops: string[],
  ): boolean {
    if (!this.holds(parent) || fresh.has(parent)) return true;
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
        const json = this.freshJson(node, parent, fresh);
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
  private setOp(node: HostNode, fresh: Set<HostNode> | undefined, ops: string[]): void {
    if (!this.holds(node) || fresh?.has(node)) return;
    const parent = node.parent && node.parent.kind !== "root" ? node.parent : null;
    if (node.kind === "input") this.followField(node);
    const wire = headJson(node, parent, this.says(node === this.root, true));
    if (wire === node.wire) return;
    node.wire = wire;
    ops.push(`{"op":"set","id":"${node.key}","node":${wire}}`);
  }

  /** A new subtree as JSON, now held by the host. */
  private freshJson(node: HostNode, parent: HostInstance, fresh: Set<HostNode>): string {
    fresh.add(node);
    if (node.kind === "input") this.followField(node);
    const wire = headJson(node, parent, this.says(false, true));
    node.wire = wire;
    this.nodes.set(node.key, node);
    if (node.kind !== "view") return wire;
    const children = node.children.map((child) => this.freshJson(child, node, fresh));
    return `${wire.slice(0, -1)},"children":[${children.join(",")}]}`;
  }

  /** A subtree the host no longer holds. */
  private forget(node: HostNode): void {
    const id = node.key;
    if (this.nodes.get(id) === node) this.nodes.delete(id);
    if (node.kind === "raw") return;
    if (node.kind === "input") this.fields.forget(id);
    for (const child of node.children) this.forget(child);
  }

  /**
   * A field goes out: what it now holds, which text its value was set over
   * and which its selection was made in.
   */
  private followField(node: InputInstance): void {
    const { value, valueRevision, selection, readOnly } = node.props;
    node.base = this.fields.field(node.key, value, valueRevision, this.stamps, readOnly === true);
    node.selectedIn = this.stampsSelections ? this.fields.selected(node.key, selection) : undefined;
  }

  private holds(node: HostNode): boolean {
    return this.nodes.get(node.key) === node;
  }
}

/** Drop the heads kept for a whole tree (`InstanceBase.head`) in a subtree. */
function forgetHeads(node: HostNode): void {
  if (node.kind === "raw") return;
  node.head = undefined;
  node.headProps = undefined;
  for (const child of node.children) forgetHeads(child);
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
