/**
 * A primitive: a component's behavior without its look (UI SDK's
 * `definePrimitive`, written for Metal). It has options, state, an api that
 * changes the state, and named parts. Each part maps the state to Metal view
 * props (focus, handlers, accessibility) and to `data-*` attributes; nothing
 * in it paints. `createParts` renders the parts, `createHook` exposes them as
 * props for plain views.
 *
 *   export const switchPrimitive = definePrimitive({
 *     name: "switch",
 *     options: { checked: "boolean", defaultChecked: "boolean", onCheckedChange: "callback" },
 *     state: (o: SwitchOptions) => ({ checked: o.checked ?? o.defaultChecked ?? false }),
 *     sync: (o) => (o.checked === undefined ? {} : { checked: o.checked }),
 *     api: (ctx) => ({ toggle: () => ctx.change("checked", !ctx.state().checked, { reason: "press" }) }),
 *   }).parts({
 *     root: (s, api) => ({ props: { focusable: true, onPress: () => api.toggle() }, data: { state: s.checked ? "checked" : "unchecked" } }),
 *     thumb: (s) => ({ data: { state: s.checked ? "checked" : "unchecked" } }),
 *   });
 *
 * The parts come in a second call so TypeScript knows the state and api
 * before it types the part functions.
 */

import { type ReactElement, type ReactNode, useMemo, useRef, useState } from "react";
import type { DataAttrs } from "../styling/resolve.ts";
import type { ChangeDetails } from "./controllable.ts";

/** What an option is, so a part can tell an option from a prop of its view. */
export type OptionKind = "boolean" | "string" | "number" | "value" | "callback";

export interface PartResult<PartState extends object = object> {
  /** Metal view props the behavior sets; `null` removes a prop, the app's included. */
  props?: Record<string, unknown>;
  /** The part's state as `data-*` attributes, for Tailwind variants. */
  data?: DataAttrs;
  /** State only this part has (an item's `selected`), for its style and children functions. */
  state?: PartState;
  /** Track pressed, hovered and focused on this part; `disabled` keeps it from being pressed. */
  control?: { disabled?: boolean };
  /**
   * `"none"`: the part draws no view of its own, only its children (a
   * popover's root). `"hidden"`: it renders nothing (a closed popover's content).
   */
  element?: "view" | "none" | "hidden";
  /** Wrap the part's rendered view: a popup's content goes into the window layer this way. */
  wrap?: (element: ReactElement) => ReactNode;
  /** Render this component instead of a `View` (an input part renders Metal's `TextInput`). */
  as?: (props: Record<string, unknown>) => ReactNode;
  /** Children the behavior adds after the app's (a slider's key stops over the track). */
  append?: ReactNode;
  /** What the part shows when the app passes no children (a select's chosen label). */
  content?: ReactNode;
}

/**
 * A part: the primitive's state and api, and the part's own options (an
 * item's `value`), to its props. It runs during render, once each time its
 * part renders, so it may call hooks as a component does (a popover's
 * content uses the layer and position hooks).
 */
// The options parameter is `never` so a part may take any options type, or none: a function
// taking `{ value: string }` is assignable to one taking `never`.
export type PartFn<State, Api> = (state: State, api: Api, options: never) => PartResult;

export interface PrimitiveContext<Options, State> {
  /** The latest state, including changes made since the last render. */
  state(): State;
  options(): Options;
  /**
   * Change a state key as a user action does: the app hears `on<Key>Change`,
   * and the primitive keeps the value unless the app controls it.
   */
  change<K extends keyof State & string>(key: K, value: State[K], details?: ChangeDetails): void;
  /** Set state the app doesn't hear about (a highlighted item). */
  set(patch: Partial<State>): void;
}

/** A primitive before its parts: what `definePrimitive` takes. */
export interface PrimitiveBase<Options extends object, State extends object, Api> {
  /** Names the `data-slot`s (`switch`, `switch-thumb`) and errors. Kebab case. */
  name: string;
  /** Every option the root takes. The rest of the root's props go to its view. */
  options: Record<string, OptionKind>;
  /** The starting state, from the first options. */
  state: (options: Options) => State;
  /** The state the app controls, from this render's options. */
  sync?: (options: Options) => Partial<State>;
  api: (context: PrimitiveContext<Options, State>) => Api;
}

export interface PrimitiveDefinition<
  Options extends object,
  State extends object,
  Api,
  Parts extends Record<string, PartFn<State, Api>>,
> extends PrimitiveBase<Options, State, Api> {
  parts: Parts;
  /** Each part's own options (an item's `value`), kept off its view. */
  partOptions?: { [K in keyof Parts]?: readonly string[] };
}

export interface PrimitiveBuilder<Options extends object, State extends object, Api> {
  /** The named parts; one must be `root`. `partOptions` lists each part's own options. */
  parts<Parts extends Record<string, PartFn<State, Api>>>(
    parts: Parts,
    partOptions?: { [K in keyof Parts]?: readonly string[] },
  ): PrimitiveDefinition<Options, State, Api, Parts>;
}

export function definePrimitive<Options extends object, State extends object, Api>(
  base: PrimitiveBase<Options, State, Api>,
): PrimitiveBuilder<Options, State, Api> {
  return {
    parts(parts, partOptions) {
      if (!("root" in parts)) throw new Error(`primitive ${base.name} has no root part`);
      return { ...base, parts, ...(partOptions ? { partOptions } : {}) };
    },
  };
}

export interface Instance<State, Api> {
  state: State;
  api: Api;
}

const callbackOf = (key: string): string => `on${key[0]?.toUpperCase() ?? ""}${key.slice(1)}Change`;

/** Run a primitive: its state (own, then what the app controls) and its api. */
export function usePrimitive<Options extends object, State extends object, Api>(
  definition: PrimitiveDefinition<Options, State, Api, Record<string, PartFn<State, Api>>>,
  options: Options,
): Instance<State, Api> {
  const [own, setOwn] = useState<State>(() => definition.state(options));
  const controlled = definition.sync?.(options) ?? {};
  const state = { ...own, ...controlled } as State;
  const latest = useRef({ state, options, controlled });
  latest.current = { state, options, controlled };

  const api = useMemo(() => {
    const context: PrimitiveContext<Options, State> = {
      state: () => latest.current.state,
      options: () => latest.current.options,
      change(key, value, details = { reason: "api" }) {
        const current = latest.current;
        if (Object.is(current.state[key], value)) return;
        const isControlled = (current.controlled as Record<string, unknown>)[key] !== undefined;
        if (!isControlled) {
          // A second change before the render compares against this one.
          current.state = { ...current.state, [key]: value };
          setOwn((previous) => ({ ...previous, [key]: value }));
        }
        const listener = (current.options as Record<string, unknown>)[callbackOf(key)];
        if (typeof listener === "function") listener(value, details);
      },
      set(patch) {
        latest.current.state = { ...latest.current.state, ...patch };
        setOwn((previous) => ({ ...previous, ...patch }));
      },
    };
    // The api reads everything through `latest`, so it is made once per
    // instance (a definition is a module constant).
    return definition.api(context);
  }, [definition]);

  return { state, api };
}
