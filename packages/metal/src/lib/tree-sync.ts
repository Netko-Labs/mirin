/**
 * Keep a host's tree in step with the committed instances. A host that
 * speaks the patch protocol (it says so with a `protocol` event) gets the
 * whole tree once, with an id on every node, and after that only what each
 * commit changed (`patch-line.ts`); any other host, or transport, gets the
 * whole tree on every commit, as before.
 * Events come back by node id and are looked up in what was sent (`sent-tree.ts`).
 */

import { takeLog } from "./commit-log.ts";
import type { FieldTexts } from "./field-texts.ts";
import type { Container, HostInstance, HostNode } from "./instances.ts";
import { finishLine, startLine } from "./line.ts";
import { putPatch } from "./patch-line.ts";
import { rootOf } from "./root-of.ts";
import { SentTree, type Told } from "./sent-tree.ts";

/** The patch protocol this driver speaks (crates/mirin-metal `PATCH_PROTOCOL`). */
export const PATCH_PROTOCOL = 1;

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

/** Where the lines go: a command or a legacy host's tree as text, what patches build as bytes with their newline. */
export interface Outlet {
  send: (line: string) => void;
  write: (line: Uint8Array) => void;
}

export class TreeSync {
  private readonly sent: SentTree;
  private patching = false;
  /** Commands asked for while the first tree is held: they go after it. */
  private held: Array<{ line: string; kind: CommandKind }> = [];
  /** The host takes focus and blur lines (its `protocol` line says `focusCommands`). */
  private focuses = false;
  /** The host takes a field's edit lines (its `protocol` line says `fieldEdits`). */
  private edits = false;
  /** The next send is the whole tree (the first, after a resync, a new root). */
  private wholeNext = true;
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
    private readonly outlet: Outlet,
    private readonly fields: FieldTexts,
    options: { awaitHost?: boolean } = {},
  ) {
    this.waiting = options.awaitHost === true;
    this.sent = new SentTree(fields);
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
    this.sent.stamps = says.rebase === true;
    this.sent.stampsSelections = says.selectionHash === true;
    this.focuses = says.focusCommands === true;
    this.edits = says.fieldEdits === true;
    const told = toldTo(says);
    if (!isSameTold(this.sent.told, told)) {
      // Looks written for a host that was not told of `onScroll` are not
      // this one's, and a tree already sent said nothing of either handler:
      // it goes again when nothing below sends it.
      this.sent.tell(told);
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
    if (this.takes(kind) && this.sent.holds(node)) this.outlet.send(line);
  }

  /** Whether the host takes a line of `kind`. */
  private takes(kind: CommandKind): boolean {
    if (kind === "edit") return this.edits;
    return kind === "scroll" ? this.sent.told.scrolls === true : this.focuses;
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
    if (!this.patching || this.wholeNext || root !== this.sent.root) {
      this.sendWhole(root);
      return;
    }
    // Worked out again when asked, from the instances: a check that it is
    // what the patches built (the tests do) must not read a cached copy.
    this.last = null;
    const isPatch = putPatch(this.sent, log, (node) => this.needsWhole(node));
    if (isPatch === null) this.sendWhole(root);
    else if (isPatch) this.outlet.write(finishLine());
  }

  /** The mounted instance behind a node id, for its event; a view with no handler has none to answer. */
  instance(id: string): HostInstance | undefined {
    return this.sent.instance(id);
  }

  /** The whole tree as the host now has it. */
  lastTree(): string | null {
    const { root } = this.sent;
    if (this.last === null && root) this.last = this.sent.wholeJson(root, null, this.patching);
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
    if (this.sent.root) visit(this.sent.root);
    return found;
  }

  private sendWhole(root: HostInstance): void {
    this.wholeNext = false;
    this.sent.startWhole(root);
    if (this.patching) {
      startLine();
      this.sent.put(root, null);
      // Worked out again when asked: a check against it must not read what the looks kept.
      this.last = null;
      this.sent.finishWhole();
      this.outlet.write(finishLine());
    } else {
      this.sent.hold(root);
      this.last = this.sent.wholeJson(root, null, false);
      this.sent.finishWhole();
      this.outlet.send(this.last);
    }
    // What was asked of the tree before it could go.
    const held = this.held;
    this.held = [];
    for (const { line, kind } of held) if (this.takes(kind)) this.outlet.send(line);
  }

  /**
   * On a legacy host a read-only field falls back to a text, another type of
   * node: a set op cannot make one of the other.
   */
  private needsWhole(node: HostNode): boolean {
    return (
      this.sent.told.readOnly !== true &&
      node.kind === "input" &&
      this.fields.readOnly(node.key) !== (node.props.readOnly === true)
    );
  }
}

/** What a host that says `says` is told of. */
function toldTo(says: HostSays): Told {
  return {
    scrolls: says.scroll === true,
    imageErrors: says.imageError === true,
    focusEvents: says.focusEvents === true,
    accessActions: says.accessRoles === true,
    readOnly: says.readOnly === true,
    pressOnRelease: says.pressOnRelease === true,
    passRightPress: says.passRightPress === true,
    cursor: says.cursor === true,
    fieldMenus: says.fieldMenus === true,
  };
}

function isSameTold(before: Told, after: Told): boolean {
  return Object.entries(after).every(
    ([name, told]) => (before[name as keyof Told] === true) === told,
  );
}
