/** @jsxImportSource react */
/**
 * A layer: what floats over the app while it is open (a menu, a popover, a
 * dialog). It goes into the window layer, closes on Escape (only the
 * topmost layer does) and on a press outside it, keeps Tab inside when it is
 * modal, and gives the keyboard back to whatever opened it when it closes.
 * From UI SDK's `bindLayer` and `createFocusRecovery`, on Metal's `occlude`,
 * `focusTrap` and window keys.
 */

import { View, type WindowKeyInfo } from "@mirinjs/metal";
import { type ReactNode, useEffect, useId, useRef } from "react";
import { portalInto, useLayerHost } from "./layer-host.tsx";

/** What the driver can move the keyboard to (a view's or a field's ref; hosts that say `focusCall`). */
export interface FocusTarget {
  focus?: (options?: { visible?: boolean }) => void;
}

export type DismissReason = "escape" | "outside-press";

export interface LayerOptions {
  open: boolean;
  onDismiss: (reason: DismissReason) => void;
  /** Keep Tab inside and block the app beneath (a dialog). Default false. */
  modal?: boolean;
  dismissOnEscape?: boolean;
  dismissOnOutsidePress?: boolean;
  /** Where the keyboard goes back when the layer closes: usually the trigger. */
  returnFocusTo?: { current: FocusTarget | null } | null;
  /** A wash drawn over the app under a modal layer (`#00000066`). */
  backdropColor?: string;
  /** The backdrop's `testID`, for checks. */
  backdropTestID?: string;
}

export interface Layer {
  /** Spread on the layer's content view. */
  props: {
    occlude: true;
    focusTrap?: true;
    onWindowKeyDown: (event: WindowKeyInfo) => void;
  };
  /** Put the content into the window layer, over a backdrop that dismisses on press. */
  portal: (content: ReactNode) => ReactNode;
  dismiss: (reason: DismissReason) => void;
  /** Whether this layer is the topmost open one. */
  isTop: () => boolean;
}

let nextId = 0;

export function useLayer({
  open,
  onDismiss,
  modal = false,
  dismissOnEscape = true,
  dismissOnOutsidePress = true,
  returnFocusTo,
  backdropColor,
  backdropTestID = "layer-backdrop",
}: LayerOptions): Layer {
  const host = useLayerHost();
  const reactId = useId();
  const id = useRef<number | null>(null);
  id.current ??= nextId++;
  const listener = useRef(onDismiss);
  listener.current = onDismiss;
  const target = useRef(returnFocusTo);
  target.current = returnFocusTo;

  useEffect(() => {
    if (!open || id.current === null) return;
    const remove = host.stack.push(id.current);
    return () => {
      remove();
      // Closed (or unmounted while open): the keyboard goes back.
      target.current?.current?.focus?.();
    };
  }, [open, host.stack]);

  const isTop = (): boolean => id.current !== null && host.stack.isTop(id.current);
  const dismiss = (reason: DismissReason): void => listener.current(reason);

  const props: Layer["props"] = {
    occlude: true,
    ...(modal ? { focusTrap: true as const } : {}),
    onWindowKeyDown: (event) => {
      if (event.key === "escape" && dismissOnEscape && isTop()) dismiss("escape");
    },
  };

  const portal = (content: ReactNode): ReactNode =>
    portalInto(
      host,
      <>
        <View
          key={`${reactId}-backdrop`}
          testID={backdropTestID}
          occlude
          onPress={dismissOnOutsidePress ? () => dismiss("outside-press") : undefined}
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            ...(modal && backdropColor ? { backgroundColor: backdropColor } : {}),
          }}
        />
        {content}
      </>,
    );

  return { props, portal, dismiss, isTop };
}
