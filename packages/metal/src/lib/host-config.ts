// conventions: >300 lines — one object React asks for whole; split when next touched
/**
 * react-reconciler host config (mutation mode): normal React — components,
 * hooks, state — drives this; commits mutate the host-instance tree, each
 * change is logged (`lib/commit-log.ts`), and `resetAfterCommit` hands the
 * container back to the renderer, which sends the native side what changed.
 */

import { createContext } from "react";
import type ReactReconciler from "react-reconciler";
import { DefaultEventPriority, NoEventPriority } from "react-reconciler/constants";
import {
  DOTS_TYPE,
  EMBED_TYPE,
  IMAGE_TYPE,
  INPUT_TYPE,
  SVG_TYPE,
  TEXT_GRID_TYPE,
  TEXT_TYPE,
  VIEW_TYPE,
} from "../components.ts";

const TEXT_TYPE_NAME: string = TEXT_TYPE;
const warnedHosts = new Set<string>();
function warnUnknownHost(type: string): void {
  if (warnedHosts.has(type)) return;
  warnedHosts.add(type);
  console.warn(`[mirin-metal] unknown host type "${type}" rendered as a view`);
}
let warnedHidden = false;
function warnHiddenContent(): void {
  if (warnedHidden) return;
  warnedHidden = true;
  console.warn(
    "[mirin-metal] content hidden while mounted (a Suspense boundary suspending again, or a hidden <Activity>) stays visible: Metal cannot hide a mounted node yet",
  );
}

import type {
  DotsProps,
  EmbedProps,
  ImageProps,
  SvgProps,
  TextGridProps,
  TextInputProps,
  TextProps,
  ViewProps,
} from "../types.ts";
import { logDirty, logMutation, noteChildren, sameProps } from "./commit-log.ts";
import type {
  Container,
  HostInstance,
  HostNode,
  HostParent,
  RawTextInstance,
} from "./instances.ts";
import {
  childrenToChange,
  EmbedNode,
  forgetHints,
  InputNode,
  insertNodeBefore,
  NO_CHILDREN,
  removeNode,
  TextNode,
  ViewNode,
} from "./instances.ts";
import { isOwnText, isSameText } from "./own-text.ts";
import { committed } from "./rest.ts";

type HostType =
  | typeof VIEW_TYPE
  | typeof TEXT_TYPE
  | typeof INPUT_TYPE
  | typeof SVG_TYPE
  | typeof IMAGE_TYPE
  | typeof DOTS_TYPE
  | typeof TEXT_GRID_TYPE
  | typeof EMBED_TYPE;
type HostProps =
  | ViewProps
  | TextProps
  | TextInputProps
  | SvgProps
  | ImageProps
  | DotsProps
  | TextGridProps
  | EmbedProps;
/** Sentinel: React requires a non-null host context even when unused. */
type HostContext = Record<string, never>;
const HOST_CONTEXT: HostContext = {};

export type HostConfig = ReactReconciler.HostConfig<
  HostType,
  HostProps,
  Container,
  HostInstance,
  RawTextInstance,
  never, // SuspenseInstance
  never, // HydratableInstance
  never, // FormInstance
  HostNode, // PublicInstance
  HostContext, // HostContext
  never, // ChildSet
  ReturnType<typeof setTimeout>,
  -1, // NoTimeout
  null // TransitionStatus
>;

let nextInstanceId = 1;
/** Strings get their own ids ("r1", …), so the instances' numbers stay what they always were. */
let nextTextId = 1;

function place(parent: HostParent, child: HostNode, before: HostNode | null): void {
  child.parent = parent;
  logMutation({ kind: "place", parent, child, before });
}

function remove(parent: HostParent, child: HostNode): void {
  noteChildren(parent);
  removeNode(parent.children, child);
  child.parent = null;
  logMutation({ kind: "remove", parent, child });
}
let currentUpdatePriority: number = NoEventPriority;

export const hostConfig: HostConfig = {
  supportsMutation: true,
  supportsPersistence: false,
  supportsHydration: false,
  isPrimaryRenderer: true,
  noTimeout: -1,

  createInstance(type, props) {
    const id = nextInstanceId++;
    // Type-only narrowing: the reconciler types props as the union across host
    // types, but the element type discriminates which props these are.
    if (type === VIEW_TYPE) return new ViewNode(id, props as ViewProps);
    if (type === TEXT_TYPE_NAME) return new TextNode(id, props as TextProps);
    if (type === INPUT_TYPE) return new InputNode(id, props as TextInputProps);
    if (type === EMBED_TYPE) return new EmbedNode(id, props as EmbedProps);
    const base = {
      id,
      key: String(id),
      children: NO_CHILDREN,
      parent: null,
      slot: -1,
      propCount: -1,
      styleCount: -1,
      wire: undefined,
      held: 0,
      heardBy: null,
    };
    if (type === SVG_TYPE) return { kind: "svg", props: props as SvgProps, ...base };
    if (type === IMAGE_TYPE) return { kind: "image", props: props as ImageProps, ...base };
    if (type === DOTS_TYPE) return { kind: "dots", props: props as DotsProps, ...base };
    if (type === TEXT_GRID_TYPE)
      return { kind: "textgrid", props: props as TextGridProps, ...base };
    // An unknown host type (e.g. a library rendering "form" with React's own
    // JSX runtime): keep its children visible as a plain view.
    warnUnknownHost(type);
    return new ViewNode(id, {} as ViewProps);
  },
  createTextInstance(text) {
    return {
      kind: "raw",
      text,
      key: `r${nextTextId++}`,
      parent: null,
      slot: -1,
      wire: undefined,
      said: undefined,
      held: 0,
    };
  },
  appendInitialChild(parent, child) {
    const { children } = parent;
    if (children === NO_CHILDREN) parent.children = [child];
    else children.push(child);
    child.parent = parent;
  },
  finalizeInitialChildren() {
    return false;
  },
  shouldSetTextContent(type, props) {
    return type === TEXT_TYPE_NAME && isOwnText((props as TextProps).children);
  },
  // A `<Text>` whose strings got something else among them: they come as nodes next.
  resetTextContent() {},
  getRootHostContext() {
    return HOST_CONTEXT;
  },
  getChildHostContext(parentHostContext) {
    return parentHostContext;
  },
  getPublicInstance(instance) {
    return instance;
  },
  prepareForCommit() {
    return null;
  },
  resetAfterCommit(container) {
    forgetHints();
    container.onCommit();
    committed();
  },
  preparePortalMount() {},
  scheduleTimeout(fn, delay) {
    return setTimeout(fn, delay);
  },
  cancelTimeout(id) {
    clearTimeout(id);
  },
  getInstanceFromNode() {
    return null;
  },
  beforeActiveInstanceBlur() {},
  afterActiveInstanceBlur() {},
  prepareScopeUpdate() {},
  getInstanceFromScope() {
    return null;
  },
  // React's own walk through what it took out, once it is done with it.
  detachDeletedInstance(instance) {
    if (instance instanceof TextNode) return;
    const { heardBy } = instance;
    if (heardBy) heardBy.forget(instance);
  },

  // A portal's container is a mounted instance; the root's is a Container.
  // A child whose parent this already is, is being moved: it leaves its old
  // place first. A new one is in no list, so none is searched for it.
  appendChild(parent, child) {
    noteChildren(parent);
    if (child.parent === parent) removeNode(parent.children, child);
    childrenToChange(parent).push(child);
    place(parent, child, null);
  },
  appendChildToContainer(container, child) {
    noteChildren(container);
    if (child.parent === container) removeNode(container.children, child);
    childrenToChange(container).push(child);
    place(container, child, null);
  },
  insertBefore(parent, child, before) {
    noteChildren(parent);
    insertNodeBefore(childrenToChange(parent), child, before, child.parent === parent);
    place(parent, child, before);
  },
  insertInContainerBefore(container, child, before) {
    noteChildren(container);
    insertNodeBefore(childrenToChange(container), child, before, child.parent === container);
    place(container, child, before);
  },
  removeChild(parent, child) {
    remove(parent, child);
  },
  removeChildFromContainer(container, child) {
    remove(container, child);
  },
  commitTextUpdate(textInstance, _oldText, newText) {
    textInstance.text = newText;
    logDirty(textInstance);
  },
  commitUpdate(instance, _type, prevProps, nextProps) {
    instance.props = nextProps;
    // A new props object every render; only a change that may be sent is logged.
    if (!sameProps(prevProps, nextProps, instance)) logDirty(instance);
    // A `<Text>`'s own strings are its children, which props compare leaves out.
    else if (
      instance.kind === "text" &&
      !isSameText((prevProps as TextProps).children, (nextProps as TextProps).children)
    ) {
      logDirty(instance);
    }
  },
  // What React calls as a Suspense boundary (or an `<Activity>`) hides and
  // shows content it keeps mounted. The reveal of content that just loaded
  // calls unhide on nodes that were never hidden, so these must exist: without
  // them that commit threw and the window stayed on the fallback. The protocol
  // has no hidden node yet, so content hidden while mounted stays drawn.
  hideInstance() {
    warnHiddenContent();
  },
  hideTextInstance() {
    warnHiddenContent();
  },
  unhideInstance() {},
  unhideTextInstance() {},
  clearContainer(container) {
    for (const child of [...container.children]) remove(container, child);
  },

  NotPendingTransition: null,
  // Type-only cast: the reconciler wants its own ReactContext declaration,
  // which structurally mismatches react's Context type; runtime shape is the
  // same createContext object.
  HostTransitionContext: createContext<null>(
    null,
  ) as unknown as HostConfig["HostTransitionContext"],
  setCurrentUpdatePriority(newPriority) {
    currentUpdatePriority = newPriority;
  },
  getCurrentUpdatePriority() {
    return currentUpdatePriority;
  },
  resolveUpdatePriority() {
    return currentUpdatePriority !== NoEventPriority ? currentUpdatePriority : DefaultEventPriority;
  },
  resetFormInstance() {},
  requestPostPaintCallback() {},
  shouldAttemptEagerTransition() {
    return false;
  },
  trackSchedulerEvent() {},
  resolveEventType() {
    return null;
  },
  resolveEventTimeStamp() {
    return -1.1;
  },
  maySuspendCommit() {
    return false;
  },
  preloadInstance() {
    return true;
  },
  startSuspendingCommit() {},
  suspendInstance() {},
  waitForCommitToBeReady() {
    return null;
  },
};
