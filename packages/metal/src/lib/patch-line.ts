/**
 * A commit as a patch line (`{"patch":[…]}`, crates/mirin-metal `patch/`):
 * React's mutations and the nodes whose props or text changed, against what
 * the host holds (`sent-tree.ts`).
 */

import type { CommitLog } from "./commit-log.ts";
import type { HostNode, HostParent, ViewInstance } from "./instances.ts";
import { putBlock, putByte, putText, startLine, textBlock } from "./line.ts";
import { longestIncreasing } from "./order.ts";
import type { SentTree } from "./sent-tree.ts";

/** React's moves in one view, at most, sent as it made them (each is one move). */
const FEWEST_FROM = 2;

/** Ops in the line being written. */
let ops = 0;

/**
 * The commit goes into the line; whether it says anything. Null when only a
 * whole tree says it, whatever is in the line then.
 */
export function putPatch(
  tree: SentTree,
  log: CommitLog,
  needsWhole: (node: HostNode) => boolean,
): boolean | null {
  startLine();
  ops = 0;
  // Prop and text updates never insert children. Avoid the move index and
  // both membership sets in this common case (selection, typing, grid rows).
  if (log.mutations.length > 0 && !putMutations(tree, log)) return null;
  // Only changed heads go out, excluding nodes sent in full by an insert.
  for (const node of log.dirty) {
    if (needsWhole(node)) return null;
    putSet(tree, node);
    // A view's strings are drawn in its `textStyle`.
    if (node.kind === "view") {
      for (const child of node.children) if (child.kind === "raw") putSet(tree, child);
    }
  }
  if (ops > 0) putBlock(PATCH_END);
  return ops > 0;
}

function startOp(): void {
  if (ops === 0) putBlock(PATCH);
  else putByte(COMMA);
  ops += 1;
}

/** False when only a whole tree says them. */
function putMutations(tree: SentTree, log: CommitLog): boolean {
  tree.startPatch();
  const moved = reordered(tree, log);
  for (const mutation of log.mutations) {
    const parent = mutation.parent;
    // The root's container itself changed: only a whole tree says that.
    if (parent.kind === "root") return false;
    // A `<Text>`'s strings are its text; inputs, icons and images have no children.
    if (parent.kind === "text") log.dirty.add(parent);
    // A parent the host doesn't hold is gone, or new with its children in its insert.
    if (parent.kind !== "view" || !tree.holds(parent) || tree.isFresh(parent)) continue;
    const { child } = mutation;
    if (mutation.kind === "remove") {
      if (!tree.holds(child)) continue;
      startOp();
      // Ids are digits, or "r" and digits: nothing in them to escape.
      putText(`{"op":"remove","id":"${child.key}"}`);
      tree.forget(child);
      continue;
    }
    // A view whose children moved: its new order goes once, below.
    if (moved.has(parent)) continue;
    const { before } = mutation;
    if (before && !tree.holds(before)) return false;
    putPlace(tree, child, parent, before);
  }
  for (const parent of moved) if (!putOrder(tree, parent, log.before.get(parent))) return false;
  return true;
}

/** `child` goes before `before`, or last: a move when the host holds it, else an insert. */
function putPlace(
  tree: SentTree,
  child: HostNode,
  parent: ViewInstance,
  before: HostNode | null,
): void {
  const where = before ? `,"before":"${before.key}"` : "";
  startOp();
  if (tree.holds(child)) {
    putText(`{"op":"move","id":"${child.key}","parent":"${parent.key}"${where}}`);
  } else {
    putText(`{"op":"insert","parent":"${parent.key}"${where},"node":`);
    tree.put(child, parent);
    putByte(BRACE_END);
  }
}

/** A `set` op when the node's head is not what the host has. */
function putSet(tree: SentTree, node: HostNode): void {
  if (!tree.holds(node)) return;
  const parent = node.parent && node.parent.kind !== "root" ? node.parent : null;
  if (node.kind === "input") tree.followField(node);
  if (!tree.look(node, parent)) return;
  startOp();
  putText(`{"op":"set","id":"${node.key}","node":`);
  tree.putHead(node);
  putByte(BRACE_END);
}

/**
 * The views the host holds whose children React moved in this commit, more
 * than `FEWEST_FROM` of them: a move or two goes as React made it.
 */
function reordered(tree: SentTree, log: CommitLog): Set<ViewInstance> {
  const moves = new Map<ViewInstance, number>();
  // A commit's moves come a view at a time: counted in a run, added up per view.
  let view: ViewInstance | null = null;
  let count = 0;
  for (const mutation of log.mutations) {
    const parent: HostParent = mutation.parent;
    if (mutation.kind !== "place" || parent.kind !== "view" || !tree.holds(mutation.child)) {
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
function putOrder(tree: SentTree, parent: ViewInstance, before: HostNode[] | undefined): boolean {
  if (!tree.holds(parent) || tree.isFresh(parent)) return true;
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
    if (!tree.holds(node)) continue;
    // Where it was among the children the host holds; not there, it came from elsewhere.
    if (before[node.slot] !== node) return false;
    held[index] = 1;
    order[heldCount] = node.slot;
    heldCount += 1;
  }
  const kept = longestIncreasing(order.subarray(0, heldCount), before.length);
  const stays = (index: number): boolean =>
    held[index] === 1 && kept[(children[index] as HostNode).slot] === 1;
  // Those after the last that stays go to the end, in order; the others
  // before the child that follows them, last to first.
  let last = count - 1;
  while (last >= 0 && !stays(last)) last -= 1;
  for (let index = last + 1; index < count; index += 1) {
    putPlace(tree, children[index] as HostNode, parent, null);
  }
  for (let index = last - 1; index >= 0; index -= 1) {
    if (stays(index)) continue;
    putPlace(tree, children[index] as HostNode, parent, children[index + 1] as HostNode);
  }
  return true;
}

const PATCH = textBlock('{"patch":[');
const PATCH_END = textBlock("]}");
const COMMA = 44;
const BRACE_END = 125;
