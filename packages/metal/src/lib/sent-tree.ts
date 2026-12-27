/**
 * What a host holds: which nodes, by the number of the whole tree that has
 * them, and what each was last sent as. A node goes into the line being
 * written (`line.ts`) from here, whole or as its head alone.
 */

import type { TextProps, TextStyle, ViewProps } from "../types.ts";
import type { FieldTexts } from "./field-texts.ts";
import {
  type HostInstance,
  type HostNode,
  type InputInstance,
  TextNode,
  type ViewInstance,
  ViewNode,
} from "./instances.ts";
import {
  Opening,
  putBlock,
  putByte,
  putCount,
  putEnd,
  putString,
  putText,
  textBlock,
} from "./line.ts";
import { type Look, LookCache } from "./look-cache.ts";
import { isSameText } from "./own-text.ts";
import { type HeadOptions, headJson, textLookJson } from "./serialize.ts";
import { viewLookJson } from "./view-props.ts";
import { putWords, saidBy } from "./words.ts";

/** Which handlers and props the host is told of (its `protocol` line says each). */
export type Told = Omit<HeadOptions, "ids" | "root">;

/** Every whole tree sent, and every patch, has a number of its own, whichever root sent it (`HostNode.held`, `fresh`). */
let linesSent = 0;

export class SentTree {
  /** The number of the last whole tree sent: each node in it, or put in it since, has it. */
  private tree = 0;
  /** The number of the line being written, or last sent. */
  private line = 0;
  /** What the host holds that can hear an event, by `InstanceBase.id`. */
  private readonly nodes = new Map<number, HostInstance>();
  private readonly views = new LookCache<ViewProps>((props) => viewLookJson(props, this.told));
  private readonly texts = new LookCache<TextProps>(textLookJson);
  /** The fields of the tree being sent, by id. */
  private readonly fieldsSent = new Set<string>();
  /** The host takes a field's `baseHash` (its `protocol` line says `rebase`). */
  stamps = false;
  /** The host takes a `selection`'s `textHash` (its `protocol` line says `selectionHash`). */
  stampsSelections = false;
  told: Told = {};
  root: HostInstance | null = null;

  constructor(private readonly fields: FieldTexts) {}

  /** The host is told of something else from now on: every look is written again. */
  tell(told: Told): void {
    this.told = told;
    this.views.clear();
  }

  /** The next line is a whole tree, from `root`. */
  startWhole(root: HostInstance): void {
    this.root = root;
    this.nodes.clear();
    this.fieldsSent.clear();
    this.startPatch();
    this.tree = this.line;
  }

  /** The whole tree is written: fields that are not in it are gone. */
  finishWhole(): void {
    this.fields.keep(this.fieldsSent);
  }

  /** The next line is a patch that puts nodes in or takes them out. */
  startPatch(): void {
    linesSent += 1;
    this.line = linesSent;
  }

  holds(node: HostNode): boolean {
    return node.held === this.tree;
  }

  /** Whether the line being written puts `node` in, children and all. */
  isFresh(node: ViewInstance): boolean {
    return node.fresh === this.line;
  }

  /** The mounted instance behind a node id, for its event; a view with no handler has none to answer. */
  instance(id: string): HostInstance | undefined {
    return this.nodes.get(Number(id));
  }

  /** A host that takes no patches has `node` and its subtree from the line being written on. */
  hold(node: HostNode): void {
    node.held = this.tree;
    if (node.kind === "raw") return;
    this.nodes.set(node.id, node);
    if (node.kind === "view") node.isHeard = true;
    // Before its head is written: that says which text its value was set over.
    if (node.kind === "input") this.followField(node);
    for (const child of node.children) this.hold(child);
  }

  /** A subtree the host no longer holds. */
  forget(node: HostNode): void {
    // By class first, as in `put`: most of a page is views and texts, which hold no others.
    if (node instanceof ViewNode) {
      node.held = 0;
      if (node.isHeard) this.nodes.delete(node.id);
      const children = node.children;
      for (let index = 0; index < children.length; index += 1) {
        this.forget(children[index] as HostNode);
      }
      return;
    }
    node.held = 0;
    if (node instanceof TextNode || node.kind === "raw") return;
    this.nodes.delete(node.id);
    if (node.kind === "input") this.fields.forget(node.key);
    for (const child of node.children) this.forget(child);
  }

  /** A node and its subtree goes into the line; the host has it from now on. */
  put(node: HostNode, parent: HostInstance | null): void {
    // By class, not by kind: ahead of time, that tells the compiler where each field is.
    if (node instanceof ViewNode) this.putView(node);
    else if (node instanceof TextNode) this.putTextNode(node);
    else {
      node.held = this.tree;
      if (node.kind === "input") this.followField(node);
      this.look(node, parent);
      this.putHead(node);
    }
  }

  private putView(node: ViewNode): void {
    const look = this.viewLook(node);
    node.held = this.tree;
    node.wire = look.text;
    node.fresh = this.line;
    VIEW.put();
    putCount(node.id);
    if (node === this.root) putText(`"${look.text}${ROOT_FILL}${CHILDREN}`);
    else putLook(look);
    const children = node.children;
    for (let index = 0; index < children.length; index += 1) {
      if (index > 0) putByte(COMMA);
      this.put(children[index] as HostNode, node);
    }
    putEnd();
  }

  private putTextNode(node: TextNode): void {
    const look = this.texts.find(node.props, node.props.style);
    const said = saidBy(node);
    node.held = this.tree;
    node.wire = look.text;
    node.said = said;
    TEXT.put();
    putCount(node.id);
    putLook(look);
    putWords(said);
    putEnd();
  }

  /** Bring what `node` was last sent as up to date; whether that changed. */
  look(node: HostNode, parent: HostInstance | null): boolean {
    let wire: string;
    let hasNewWords = false;
    switch (node.kind) {
      case "view":
        wire = this.viewLook(node).text;
        break;
      case "text": {
        wire = this.texts.find(node.props, node.props.style).text;
        const said = saidBy(node);
        hasNewWords = !isSameText(node.said, said);
        node.said = said;
        break;
      }
      case "raw": {
        // A string placed directly in a view is drawn in the view's `textStyle`.
        const style = textStyleOf(parent);
        wire = this.texts.find({ style }, style).text;
        hasNewWords = node.said !== node.text;
        node.said = node.text;
        break;
      }
      default:
        this.nodes.set(node.id, node);
        wire = headJson(node, parent, { ...this.told, ids: true, root: node === this.root });
    }
    if (wire === node.wire) return hasNewWords;
    node.wire = wire;
    return true;
  }

  /** A node's head goes into the line, from what `look` kept of it. */
  putHead(node: HostNode): void {
    switch (node.kind) {
      case "view":
        VIEW.put();
        putCount(node.id);
        putText(`"${node.wire}${node === this.root ? ROOT_FILL : ""}}}`);
        break;
      case "text":
        TEXT.put();
        putCount(node.id);
        putText(`"${node.wire}${CHILDREN}`);
        putWords(node.said);
        putEnd();
        break;
      case "raw":
        TEXT.put();
        putText(`${node.key}"${node.wire}${CHILDREN}`);
        putString(node.text);
        putEnd();
        break;
      default:
        putText(node.wire ?? "{}");
    }
  }

  /** A node and its subtree as JSON, every head written anew: what a host that takes no patches is sent. */
  wholeJson(node: HostNode, parent: HostInstance | null, ids: boolean): string {
    const head = headJson(node, parent, { ...this.told, ids, root: node === this.root });
    if (node.kind !== "view") return head;
    const children = node.children.map((child) => this.wholeJson(child, node, ids));
    return `${head.slice(0, -1)},"children":[${children.join(",")}]}`;
  }

  /**
   * A field goes out: what it now holds, which text its value was set over
   * and which its selection was made in.
   */
  followField(node: InputInstance): void {
    const { value, valueRevision, selection, readOnly } = node.props;
    this.fieldsSent.add(node.key);
    node.base = this.fields.field(node.key, value, valueRevision, this.stamps, readOnly === true);
    node.selectedIn = this.stampsSelections ? this.fields.selected(node.key, selection) : undefined;
  }

  private viewLook(node: ViewInstance): Look {
    const look = this.views.find(node.props, node.props.style);
    if (look.isHeard) {
      node.isHeard = true;
      this.nodes.set(node.id, node);
    }
    return look;
  }
}

/** What follows a node's id, up to its children: as bytes from the second time a look is seen. */
function putLook(look: Look): void {
  if (look.isRepeated) {
    look.block ??= textBlock(`"${look.text}${CHILDREN}`);
    putBlock(look.block);
  } else {
    putText(`"${look.text}${CHILDREN}`);
  }
}

function textStyleOf(parent: HostInstance | null): TextStyle | undefined {
  return parent?.kind === "view" ? parent.props.textStyle : undefined;
}

const VIEW = new Opening("view");
const TEXT = new Opening("text");
/** The root has no flex parent to grow into; it always fills the window. */
const ROOT_FILL = ',"fill":true';
const CHILDREN = '},"children":[';
const COMMA = 44;
