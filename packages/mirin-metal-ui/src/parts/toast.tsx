/** @jsxImportSource react */
/**
 * Toasts: short notices that come and go on their own. `toast()` adds one
 * from anywhere; a `Toast.Region` shows the list in a corner of the window
 * layer, each as the app draws it with `Toast.Root` and its parts. A toast
 * is read out by screen readers (an `alert` at once, a `status` at a pause),
 * leaves after its `duration` (the pointer over it pauses the count), and
 * its action and close buttons dismiss it.
 *
 *   toast({ title: "Moved to the Trash", action: { label: "Undo", onPress: undo } });
 *
 *   <Toast.Region position="bottom-right">
 *     {(t) => (
 *       <Toast.Root key={t.id} toast={t}>
 *         <Toast.Title><Text>{t.title}</Text></Toast.Title>
 *         {t.action && <Toast.Action><Text>{t.action.label}</Text></Toast.Action>}
 *       </Toast.Root>
 *     )}
 *   </Toast.Region>
 */

import { View, type ViewStyle } from "@mirinjs/metal";
import { type ReactElement, type ReactNode, useEffect, useRef, useSyncExternalStore } from "react";
import { portalInto, useLayerHost } from "../behaviors/layer-host.tsx";
import { createParts, definePrimitive } from "../kernel/index.ts";

export interface ToastData {
  id: string;
  title?: string;
  description?: string;
  /** `alert` is read out at once; `status` (the default) at a pause. */
  kind?: "status" | "alert";
  /** ms before it leaves; `Infinity` keeps it until dismissed. */
  duration?: number;
  action?: { label: string; onPress: () => void };
}

export const TOAST_DURATION_MS = 5000;

export interface Toaster {
  add(toast: Omit<ToastData, "id"> & { id?: string }): string;
  dismiss(id: string): void;
  list(): readonly ToastData[];
  subscribe(listener: () => void): () => void;
}

export function createToaster(): Toaster {
  let toasts: readonly ToastData[] = [];
  let next = 0;
  const listeners = new Set<() => void>();
  const changed = (): void => {
    for (const listener of listeners) listener();
  };
  return {
    add(toast) {
      const id = toast.id ?? `toast-${++next}`;
      toasts = [...toasts.filter((each) => each.id !== id), { ...toast, id }];
      changed();
      return id;
    },
    dismiss(id) {
      const before = toasts.length;
      toasts = toasts.filter((each) => each.id !== id);
      if (toasts.length !== before) changed();
    },
    list: () => toasts,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** The app's toaster, used by `toast()` and by a `Toast.Region` given none. */
export const toaster: Toaster = createToaster();

/** Show a toast; returns its id, for `toaster.dismiss`. */
export function toast(options: Omit<ToastData, "id"> & { id?: string }): string {
  return toaster.add(options);
}

export function useToasts(source: Toaster = toaster): readonly ToastData[] {
  return useSyncExternalStore(source.subscribe, source.list);
}

export interface ToastRootOptions {
  toast: ToastData;
  toaster?: Toaster;
}

export const toastPrimitive = definePrimitive({
  name: "toast",
  options: { toast: "value", toaster: "value" },
  state: (options: ToastRootOptions) => ({
    toast: options.toast,
    toaster: options.toaster ?? toaster,
    paused: false,
  }),
  sync: (options) => ({ toast: options.toast, toaster: options.toaster ?? toaster }),
  api: (context) => ({
    dismiss: () => context.state().toaster.dismiss(context.state().toast.id),
    pause: (paused: boolean) => context.set({ paused }),
  }),
}).parts({
  root: (state, api) => {
    const left = useRef(state.toast.duration ?? TOAST_DURATION_MS);
    useEffect(() => {
      if (state.paused || !Number.isFinite(left.current)) return;
      const started = Date.now();
      const timer = setTimeout(() => api.dismiss(), left.current);
      return () => {
        clearTimeout(timer);
        left.current -= Date.now() - started;
      };
    }, [state.paused, api]);
    const isAlert = state.toast.kind === "alert";
    return {
      props: {
        accessibilityRole: isAlert ? "alert" : "status",
        accessibilityLiveRegion: isAlert ? "assertive" : "polite",
        onHoverChange: (hovered: boolean) => api.pause(hovered),
      },
      data: { state: "open", kind: state.toast.kind ?? "status", paused: state.paused },
    };
  },
  title: () => ({}),
  description: () => ({}),
  action: (state, api) => ({
    props: {
      focusable: true,
      accessibilityRole: "button",
      onPress: () => {
        state.toast.action?.onPress();
        api.dismiss();
      },
    },
    control: {},
  }),
  close: (_state, api) => ({
    props: { focusable: true, accessibilityRole: "button", onPress: () => api.dismiss() },
    control: {},
  }),
});

const toastParts = createParts(toastPrimitive);

export type RegionPosition =
  | "top-left"
  | "top-right"
  | "bottom-left"
  | "bottom-right"
  | "top"
  | "bottom";

const MARGIN = 16;

function placeRegion(position: RegionPosition): ViewStyle {
  const isTop = position.startsWith("top");
  const isLeft = position.endsWith("left");
  const isRight = position.endsWith("right");
  return {
    position: "absolute",
    ...(isTop ? { top: MARGIN } : { bottom: MARGIN }),
    ...(isLeft ? { left: MARGIN } : {}),
    ...(isRight ? { right: MARGIN } : {}),
    ...(!isLeft && !isRight ? { left: 0, right: 0, alignItems: "center" } : {}),
    flexDirection: "column",
    gap: 8,
  };
}

/** Where toasts show: in the window layer, at a corner. Newest last. */
function Region({
  children,
  position = "bottom-right",
  toaster: source = toaster,
}: {
  children: (toast: ToastData) => ReactNode;
  position?: RegionPosition;
  toaster?: Toaster;
}): ReactElement | null {
  const toasts = useToasts(source);
  const host = useLayerHost();
  if (toasts.length === 0) return null;
  return (
    <>
      {portalInto(
        host,
        <View testID="toast-region" style={placeRegion(position)}>
          {toasts.map((each) => children(each))}
        </View>,
      )}
    </>
  );
}

export const Toast = { ...toastParts, Region };
