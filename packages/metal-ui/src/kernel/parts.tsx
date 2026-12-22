/**
 * A primitive's parts as components (`Switch.Root`, `Switch.Thumb`) and as
 * a hook for plain views. Every part takes `style` and `className` (each a
 * value or a function of the part's state), `children` (a node or a function
 * of state), `render` (replace the view, keep the behavior), and any Metal
 * view prop, composed with the behavior's (`merge.ts`).
 */

import { type TextStyle, View, type ViewProps } from "@mirinjs/metal";
import { createContext, type ReactElement, type ReactNode, useContext } from "react";
import {
  type ClassInput,
  type DataAttrs,
  resolveStyle,
  type StyleInput,
  useClassResolver,
} from "../styling/resolve.ts";
import { useTheme } from "../styling/theme.ts";
import { type ControlFlags, useControlState } from "./control-state.ts";
import { composeHandlers, mergeProps, type Preventable } from "./merge.ts";
import {
  type Instance,
  type PartFn,
  type PartResult,
  type PrimitiveDefinition,
  usePrimitive,
} from "./primitive.ts";

// Type-level `any` in the two helpers below: they only read a part function's
// parameter and return types; `unknown` there would stop the inference.
// biome-ignore lint/suspicious/noExplicitAny: type-level inference only
type PartOptionsOf<F> = F extends (state: any, api: any, options: infer O) => any
  ? unknown extends O
    ? object
    : O
  : object;
type PartStateOf<F> = F extends (...args: never[]) => PartResult<infer S> ? S : object;

/** The state a part's style, className and children functions see. */
export type PartState<State, F> = State & PartStateOf<F> & ControlFlags;

/** A view's handlers as a part passes them: an object event can be prevented (`merge.ts`). */
export type PreventableHandlers<P> = {
  [K in keyof P]: K extends `on${string}`
    ? NonNullable<P[K]> extends (event: infer E, ...rest: infer R) => infer Out
      ? E extends object
        ? (event: Preventable<E>, ...rest: R) => Out
        : P[K]
      : P[K]
    : P[K];
};

export type PartProps<S, PartOptions = object> = PartOptions &
  PreventableHandlers<Omit<ViewProps, "style" | "children">> & {
    style?: StyleInput<S>;
    className?: ClassInput<S>;
    children?: ReactNode | ((state: S) => ReactNode);
    render?: (props: ViewProps, state: S) => ReactElement;
  };

type Definition<
  O extends object,
  S extends object,
  A,
  P extends Record<string, PartFn<S, A>>,
> = PrimitiveDefinition<O, S, A, P>;

const IDLE: ControlFlags = { pressed: false, hovered: false, focused: false, focusVisible: false };
const kebab = (key: string): string =>
  key.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);
const pascal = (key: string): string => `${key[0]?.toUpperCase() ?? ""}${key.slice(1)}`;

function take(
  props: Record<string, unknown>,
  keys: Iterable<string>,
): [Record<string, unknown>, Record<string, unknown>] {
  const taken: Record<string, unknown> = {};
  const rest = { ...props };
  for (const key of keys) {
    if (key in rest) {
      taken[key] = rest[key];
      delete rest[key];
    }
  }
  return [taken, rest];
}

interface PartViewProps {
  slot: string;
  fn: PartFn<object, unknown>;
  partOptions: readonly string[];
  instance: Instance<object, unknown>;
  props: Record<string, unknown>;
}

function PartView({ slot, fn, partOptions, instance, props }: PartViewProps): ReactNode {
  const [own, viewProps] = take(props, partOptions);
  const { style, className, children, render, textStyle, ...rest } = viewProps;
  const result = fn(instance.state, instance.api, own as never);
  const control = useControlState({ disabled: result.control?.disabled });
  const resolver = useClassResolver();
  const tokens = useTheme();
  const tracks = result.control !== undefined;
  const flags = tracks ? control.flags : IDLE;
  const state = { ...instance.state, ...result.state, ...flags };
  const data: DataAttrs = {
    slot,
    ...result.data,
    ...(tracks
      ? { pressed: flags.pressed, focused: flags.focused, focusVisible: flags.focusVisible }
      : {}),
  };
  const { style: base, ...behavior } = result.props ?? {};
  if (tracks) {
    for (const [key, handler] of Object.entries(control.props)) {
      behavior[key] = composeHandlers(
        behavior[key] as ((...args: unknown[]) => void) | undefined,
        handler as (...args: unknown[]) => void,
      );
    }
  }
  const resolved = resolveStyle(
    {
      state,
      data,
      base: base as ViewProps["style"],
      className: className as ClassInput<typeof state> | undefined,
      style: style as StyleInput<typeof state> | undefined,
      textStyle: textStyle as TextStyle | undefined,
    },
    resolver,
    tokens,
  );
  if (resolved.hidden || result.element === "hidden") return null;
  const given =
    typeof children === "function"
      ? (children as (s: object) => ReactNode)(state)
      : (children as ReactNode);
  const content =
    result.append === undefined ? (
      (given ?? result.content)
    ) : (
      <>
        {given ?? result.content}
        {result.append}
      </>
    );
  if (result.element === "none") return <>{content}</>;
  const merged = mergeProps(behavior, rest) as ViewProps;
  merged.style = resolved.style;
  if (resolved.textStyle) merged.textStyle = resolved.textStyle;
  const As = result.as;
  if (As) {
    // A text field has no text style of its own: its words' color, size and
    // family, and the input-only looks, go into its one style.
    const words = resolved.textStyle ?? {};
    merged.style = {
      ...merged.style,
      ...(words.color === undefined ? {} : { color: words.color }),
      ...(words.fontSize === undefined ? {} : { fontSize: words.fontSize }),
      ...(words.fontFamily === "monospace" ? { fontFamily: "monospace" } : {}),
      ...resolved.input,
    } as ViewProps["style"];
    delete merged.textStyle;
  }
  const element =
    typeof render === "function" ? (
      (render as (p: ViewProps, s: object) => ReactElement)({ ...merged, children: content }, state)
    ) : As ? (
      <As {...(merged as Record<string, unknown>)} />
    ) : (
      <View {...merged}>{content}</View>
    );
  return result.wrap ? result.wrap(element) : element;
}

type RootProps<O extends object, S, P extends Record<string, unknown>> = O &
  PartProps<PartState<S, P["root"]>, PartOptionsOf<P["root"]>>;

export type Parts<O extends object, S extends object, A, P extends Record<string, PartFn<S, A>>> = {
  Root: (props: RootProps<O, S, P>) => ReactElement | null;
} & {
  [K in Exclude<keyof P, "root"> as Capitalize<K & string>]: (
    props: PartProps<PartState<S, P[K]>, PartOptionsOf<P[K]>>,
  ) => ReactElement | null;
};

/** The parts as components: `Root` runs the primitive, the others read it. */
export function createParts<
  O extends object,
  S extends object,
  A,
  P extends Record<string, PartFn<S, A>>,
>(definition: Definition<O, S, A, P>): Parts<O, S, A, P> {
  const Context = createContext<Instance<object, unknown> | null>(null);
  const general = definition as unknown as Definition<
    object,
    object,
    unknown,
    Record<string, PartFn<object, unknown>>
  >;
  const optionKeys = Object.keys(definition.options);
  const slotOf = (part: string): string =>
    part === "root" ? definition.name : `${definition.name}-${kebab(part)}`;
  const partOptionsOf = (part: string): readonly string[] =>
    (definition.partOptions as Record<string, readonly string[] | undefined> | undefined)?.[part] ??
    [];

  const components: Record<string, (props: Record<string, unknown>) => ReactElement | null> = {};
  for (const part of Object.keys(definition.parts)) {
    const fn = general.parts[part] as PartFn<object, unknown>;
    if (part === "root") {
      const Root = (props: Record<string, unknown>): ReactElement => {
        const [options, rest] = take(props, optionKeys);
        const instance = usePrimitive(general, options);
        return (
          <Context.Provider value={instance}>
            <PartView
              slot={slotOf(part)}
              fn={fn}
              partOptions={partOptionsOf(part)}
              instance={instance}
              props={rest}
            />
          </Context.Provider>
        );
      };
      Root.displayName = `${pascal(definition.name)}.Root`;
      components.Root = Root;
      continue;
    }
    const name = `${pascal(definition.name)}.${pascal(part)}`;
    const Part = (props: Record<string, unknown>): ReactElement | null => {
      const instance = useContext(Context);
      if (!instance) throw new Error(`<${name}> must be inside <${pascal(definition.name)}.Root>`);
      return (
        <PartView
          slot={slotOf(part)}
          fn={fn}
          partOptions={partOptionsOf(part)}
          instance={instance}
          props={props}
        />
      );
    };
    Part.displayName = name;
    components[pascal(part)] = Part;
  }
  return components as unknown as Parts<O, S, A, P>;
}

export interface PrimitiveHook<S, A, P extends Record<string, unknown>> {
  state: S;
  api: A;
  /** A part's Metal props and attributes, to spread on a plain view. Pressed/hovered/focused are `useControlState`'s. */
  part<K extends keyof P & string>(
    part: K,
    options?: PartOptionsOf<P[K]>,
  ): { props: Record<string, unknown>; data: DataAttrs; state: S & PartStateOf<P[K]> };
}

/** The primitive as a hook, for components built from plain views. */
export function createHook<
  O extends object,
  S extends object,
  A,
  P extends Record<string, PartFn<S, A>>,
>(definition: Definition<O, S, A, P>): (options: O) => PrimitiveHook<S, A, P> {
  const general = definition as unknown as Definition<
    object,
    object,
    unknown,
    Record<string, PartFn<object, unknown>>
  >;
  return (options) => {
    const instance = usePrimitive(general, options) as Instance<S, A>;
    return {
      state: instance.state,
      api: instance.api,
      part(part, partOptions) {
        const fn = definition.parts[part] as unknown as PartFn<S, A>;
        const result = fn(instance.state, instance.api, (partOptions ?? {}) as never);
        const slot = part === "root" ? definition.name : `${definition.name}-${kebab(part)}`;
        return {
          props: result.props ?? {},
          data: { slot, ...result.data },
          state: { ...instance.state, ...result.state } as S & PartStateOf<P[typeof part]>,
        };
      },
    };
  };
}
