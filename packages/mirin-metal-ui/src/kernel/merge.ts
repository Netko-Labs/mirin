/**
 * How a part's own props and the app's meet (kernel rule 5): handlers
 * compose, the app's first, and the app can skip the behavior's by calling
 * `preventDefault()` on the event; the props a behavior needs to work
 * (focus, traps, occlusion) stay the behavior's; everything else is the
 * app's to set. A behavior that sets a handler to `null` removes it, the
 * app's included (a disabled button drops `onPress`).
 */

/** A Metal event the app may stop the behavior from acting on. */
export type Preventable<E> = E & {
  preventDefault(): void;
  readonly defaultPrevented: boolean;
};

/** Props a behavior owns: an app value would break the behavior, so it is ignored. */
const OWNED = new Set([
  "focusable",
  "focusGroup",
  "selectsOnFocus",
  "focusTrap",
  "occlude",
  "onWindowKeyDown",
]);

type Handler = (...args: unknown[]) => void;

const isHandlerKey = (key: string): boolean => key.length > 2 && key.startsWith("on");

function preventable(event: object): Preventable<object> {
  let prevented = false;
  const copy = { ...event };
  Object.defineProperties(copy, {
    preventDefault: {
      value: (): void => {
        prevented = true;
      },
    },
    defaultPrevented: { get: (): boolean => prevented },
  });
  return copy as Preventable<object>;
}

/** The app's handler, then the behavior's unless the app prevented it. */
export function composeHandlers(
  app: Handler | undefined,
  own: Handler | undefined,
): Handler | undefined {
  if (!app) return own;
  if (!own) return app;
  return (...args: unknown[]) => {
    const [first, ...rest] = args;
    if (first !== null && typeof first === "object") {
      const event = preventable(first);
      app(event, ...rest);
      if (!event.defaultPrevented) own(first, ...rest);
      return;
    }
    app(...args);
    own(...args);
  };
}

type RefLike = ((value: unknown) => void) | { current: unknown } | null | undefined;

/** One ref callback that sets both (the behavior keeps a handle, the app gets one too). */
export function composeRefs(...refs: unknown[]): (value: unknown) => void {
  return (value) => {
    for (const ref of refs as RefLike[]) {
      if (typeof ref === "function") ref(value);
      else if (ref && typeof ref === "object" && "current" in ref) ref.current = value;
    }
  };
}

/**
 * The props a part renders with. `own` are the behavior's, `app` the ones
 * the app passed (its options already taken out).
 */
export function mergeProps(
  own: Record<string, unknown>,
  app: Record<string, unknown>,
): Record<string, unknown> {
  const merged: Record<string, unknown> = { ...own };
  for (const [key, value] of Object.entries(app)) {
    if (value === undefined || OWNED.has(key)) continue;
    if (isHandlerKey(key) && typeof value === "function") {
      if (own[key] === null) continue;
      merged[key] = composeHandlers(value as Handler, own[key] as Handler | undefined);
      continue;
    }
    if (key === "ref" && own.ref) {
      merged.ref = composeRefs(own.ref, value);
      continue;
    }
    if (key === "accessibilityState" && typeof own[key] === "object" && typeof value === "object") {
      merged[key] = { ...(own[key] as object), ...(value as object) };
      continue;
    }
    merged[key] = value;
  }
  for (const [key, value] of Object.entries(merged)) if (value === null) delete merged[key];
  return merged;
}
