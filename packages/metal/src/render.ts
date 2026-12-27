/**
 * Public entry: mount normal React onto a native transport. Each commit
 * sends the native renderer the host tree, or only what changed when the
 * host takes patches (`lib/tree-sync.ts`); events come back keyed by node id
 * and invoke the matching handler of that node's current props.
 */

import type { ReactNode } from "react";
import ReactReconciler from "react-reconciler";
import { ConcurrentRoot } from "react-reconciler/constants";
import {
  ActiveStore,
  AppearanceStore,
  ChromeStore,
  chromeFromEvent,
  GlassStore,
  ProtocolStore,
  withAppearance,
  withChrome,
  withGlass,
} from "./chrome.ts";
import { FieldTexts } from "./lib/field-texts.ts";
import { announces, HOST_WORD_MS } from "./lib/handshake.ts";
import { hostConfig } from "./lib/host-config.ts";
import type { Container, HostInstance } from "./lib/instances.ts";
import { sendLine } from "./lib/outlet.ts";
import { TreeSync } from "./lib/tree-sync.ts";
import { withoutUserTiming } from "./lib/user-timing.ts";
import { ScaleStore, withScale } from "./scale.ts";
import type { Modifiers, NativeEvent, NativeRoot, NativeTransport } from "./types.ts";
import { WindowControls, withWindowControls } from "./window-controls.ts";

/** What a host older than `MIRIN_METAL_FOCUS` reports: no keys held. */
const NO_MODIFIERS: Modifiers = { shift: false, control: false, alt: false, super: false };

const reconciler = withoutUserTiming(() => ReactReconciler(hostConfig));
// Type-only cast: @types/react-reconciler 0.32 doesn't declare this 0.33 export.
const syncReconciler = reconciler as unknown as { flushSyncFromReconciler<R>(fn: () => R): R };

/** Events a person makes one at a time, whose updates must render before the next one (React DOM's discrete events). */
const DISCRETE: ReadonlySet<NativeEvent["type"]> = new Set([
  "press",
  "change",
  "submit",
  "key",
  "selection",
  "runpress",
  "keydown",
  "windowkey",
  "contextmenu",
  "drop",
  "focus",
  "accessaction",
]);

function reportError(error: unknown): void {
  console.error("[mirin-metal]", error);
}

/**
 * Render `children` into another mounted host view (a portal). Context flows
 * through as in React DOM portals; overlays use it to escape clipping.
 */
export function createPortal(children: ReactNode, container: unknown, key?: string): ReactNode {
  // Type-only cast: the reconciler types the container as its Container, but
  // any mounted host instance (which also has `children`) works as a target.
  // Type-only cast: react-reconciler ships its own ReactPortal declaration that
  // does not overlap @types/react's; the runtime object is the same.
  return reconciler.createPortal(
    children,
    container as Container,
    null,
    key ?? null,
  ) as unknown as ReactNode;
}

/** Render a React element tree into the native UI. */
export function render(element: ReactNode, transport: NativeTransport): NativeRoot {
  const fields = new FieldTexts();
  const chrome = new ChromeStore();
  const glass = new GlassStore();
  const active = new ActiveStore();
  const appearance = new AppearanceStore();
  const scale = new ScaleStore();
  const said = new ProtocolStore();
  let disposed = false;
  const send = (line: string): void => {
    if (!disposed) transport.send(line);
  };
  const controls = new WindowControls(send);
  const container: Container = {
    kind: "root",
    children: [],
    onCommit() {
      sync.commit();
    },
    command(node, line, kind) {
      sync.command(node, line, kind);
    },
  };
  // A host that says its protocol first gets the first tree once, after it has said it.
  const awaitHost = announces(transport);
  const outlet = {
    send,
    write: (line: Uint8Array): void => {
      if (!disposed) sendLine(transport, line);
    },
  };
  const sync = new TreeSync(container, outlet, fields, { awaitHost });
  let silence: ReturnType<typeof setTimeout> | null = awaitHost
    ? setTimeout(() => {
        silence = null;
        sync.hostSilent();
      }, HOST_WORD_MS)
    : null;
  const heard = (): void => {
    if (silence !== null) clearTimeout(silence);
    silence = null;
  };
  // A node's handlers are its current props: what the host was last sent.
  const view = (id: string) => {
    const node: HostInstance | undefined = sync.instance(id);
    return node?.kind === "view" ? node.props : undefined;
  };
  const input = (id: string) => {
    const node: HostInstance | undefined = sync.instance(id);
    return node?.kind === "input" ? node.props : undefined;
  };
  // A throwing handler is reported and the app keeps running, as in React DOM.
  // A discrete event (a press, a keystroke, a change) is handled at discrete
  // priority and its updates are rendered before the next event is handled,
  // as React DOM does: a press right after typing then sees the typed text,
  // not the handlers of a render that hadn't caught up yet.
  transport.onEvent((event) => {
    if (disposed) return;
    try {
      if (DISCRETE.has(event.type)) syncReconciler.flushSyncFromReconciler(() => dispatch(event));
      else dispatch(event);
    } catch (error) {
      reportError(error);
    }
  });
  function dispatch(event: NativeEvent): void {
    switch (event.type) {
      case "press":
        view(event.nodeId)?.onPress?.({
          bounds: event.bounds,
          modifiers: event.modifiers ?? NO_MODIFIERS,
        });
        break;
      case "change":
        // Typed on a text the app has since replaced: the host reports it again, on the app's value.
        if (!fields.typed(event.nodeId, event.value, event.baseHash, event.textHash)) break;
        input(event.nodeId)?.onChangeText?.(event.value);
        break;
      case "submit":
        input(event.nodeId)?.onSubmitEditing?.(event.value);
        break;
      case "key":
        if (event.value === "Shift+Tab") input(event.nodeId)?.onShiftTab?.();
        else input(event.nodeId)?.onKeyPress?.(event.value);
        break;
      case "selection":
        // A selection in a text the app has since replaced is late: its offsets are not into the value.
        if (!fields.holds(event.nodeId, event.textHash)) break;
        input(event.nodeId)?.onSelectionChange?.({ start: event.start, end: event.end });
        break;
      case "runpress":
        input(event.nodeId)?.onRunPress?.({
          run: event.run,
          offset: event.offset,
          modifiers: event.modifiers,
        });
        break;
      case "hover":
        view(event.nodeId)?.onHoverChange?.(event.hovered, event.bounds);
        break;
      case "focus": {
        const info = { focused: event.focused, visible: event.visible };
        const node = sync.instance(event.nodeId);
        if (node?.kind === "view" || node?.kind === "input") node.props.onFocusChange?.(info);
        break;
      }
      case "accessaction":
        view(event.nodeId)?.onAccessibilityAction?.({ action: event.action });
        break;
      case "pointer": {
        const { nodeId: _id, type: _type, ...info } = event;
        view(event.nodeId)?.onPointer?.(info);
        break;
      }
      case "resize":
        view(event.nodeId)?.onLayout?.(event.bounds);
        break;
      case "contextmenu": {
        const at = { x: event.x, y: event.y, modifiers: event.modifiers ?? NO_MODIFIERS };
        // A field's says where in its text; a view's says only where.
        if (event.offset !== undefined)
          input(event.nodeId)?.onContextMenu?.({ ...at, offset: event.offset });
        else view(event.nodeId)?.onContextMenu?.(at);
        break;
      }
      case "keydown": {
        const { nodeId: _id, type: _type, ...info } = event;
        view(event.nodeId)?.onKeyDown?.(info);
        break;
      }
      case "windowkey": {
        const { nodeId: _id, type: _type, ...info } = event;
        view(event.nodeId)?.onWindowKeyDown?.(info);
        break;
      }
      case "wheel":
        view(event.nodeId)?.onWheel?.({ dx: event.dx, dy: event.dy });
        break;
      case "scroll":
        view(event.nodeId)?.onScroll?.({
          contentOffset: { x: event.x, y: event.y },
          contentSize: { width: event.contentWidth, height: event.contentHeight },
          layoutMeasurement: { width: event.width, height: event.height },
        });
        break;
      case "imageerror": {
        const node = sync.instance(event.nodeId);
        if (node?.kind === "image") node.props.onError?.({ error: event.error });
        break;
      }
      case "drop": {
        const { nodeId: _id, type: _type, ...info } = event;
        view(event.nodeId)?.onDrop?.(info);
        break;
      }
      case "dragend":
        view(event.nodeId)?.onDragEnd?.({ dropped: event.dropped });
        break;
      case "chrome":
        chrome.set(chromeFromEvent(event));
        break;
      case "glass":
        glass.hear(event);
        break;
      case "active":
        active.hear(event);
        break;
      case "appearance":
        appearance.hear(event);
        break;
      case "scale":
        scale.hear(event);
        break;
      case "protocol":
        glass.hear(event);
        said.hear(event);
        controls.hear(event);
        heard();
        sync.hostPatches(event.patches, {
          rebase: event.rebase === true,
          selectionHash: event.selectionHash === true,
          scroll: event.scroll === true,
          imageError: event.imageError === true,
          focusCommands: event.focusCommands === true,
          fieldEdits: event.fieldEdits === true,
          focusEvents: event.focusEvents === true,
          accessRoles: event.accessRoles === true,
          readOnly: event.readOnly === true,
          pressOnRelease: event.pressOnRelease === true,
          passRightPress: event.passRightPress === true,
          cursor: event.cursor === true,
          fieldMenus: event.fieldMenus === true,
        });
        break;
      case "resync":
        sync.resync();
        break;
      case "layout":
      case "settled":
      case "frame":
      case "close-request":
      case "visibility":
      case "typing":
        break;
    }
  }

  const root = reconciler.createContainer(
    container,
    ConcurrentRoot,
    null,
    false,
    null,
    "mirin-metal",
    reportError,
    reportError,
    reportError,
    () => {},
    null,
  );
  reconciler.updateContainer(
    withChrome(
      chrome,
      withGlass(
        glass,
        active,
        said,
        withAppearance(appearance, withScale(scale, withWindowControls(controls, element))),
      ),
    ),
    root,
    null,
    null,
  );

  // Either side can end the window. Mark it disposed before effect cleanups
  // run, since releasing window controls normally sends another host line.
  function dispose(): void {
    if (disposed) return;
    disposed = true;
    heard();
    syncReconciler.flushSyncFromReconciler(() =>
      reconciler.updateContainer(null, root, null, null),
    );
  }
  transport.onClose(dispose);

  return {
    unmount() {
      if (disposed) return;
      dispose();
      transport.close();
    },
    lastTree() {
      return sync.lastTree();
    },
    nodeId(testID) {
      return disposed ? undefined : sync.nodeId(testID);
    },
  };
}
