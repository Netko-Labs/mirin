/**
 * What a view or a field says to assistive technology, as the host takes it
 * (crates/mirin-metal `tree/access.rs` `AccessProps`): React Native's
 * accessibility props, worked out once per head.
 */

import type { AccessibilityProps } from "../types.ts";

/** `access` on a view or an input. */
export interface AccessNodeProps {
  role?: string;
  label?: string;
  selected?: boolean;
  checked?: boolean | "mixed";
  pressed?: boolean | "mixed";
  expanded?: boolean;
  disabled?: boolean;
  invalid?: boolean;
  required?: boolean;
  readonly?: boolean;
  multiselectable?: boolean;
  orientation?: "horizontal" | "vertical";
  value?: { min?: number; max?: number; now?: number; text?: string };
  live?: "polite" | "assertive";
  labelledBy?: string[];
  describedBy?: string[];
  controls?: string[];
}

/** A state's on, off or mixed; anything else is left out. */
function tristate(value: unknown): boolean | "mixed" | undefined {
  return typeof value === "boolean" || value === "mixed" ? value : undefined;
}

/** A yes or no; anything else is left out. */
function flag(value: unknown): boolean | undefined {
  return typeof value === "boolean" ? value : undefined;
}

/** Names as a list (one name may be given alone); empty names are left out. */
function names(value: string | readonly string[] | undefined): string[] | undefined {
  if (value === undefined) return undefined;
  const list = (typeof value === "string" ? [value] : value).filter(
    (name): name is string => typeof name === "string" && name !== "",
  );
  return list.length > 0 ? list : undefined;
}

/** A value's numbers that are finite, and its words. */
function valueOf(value: AccessibilityProps["accessibilityValue"]): AccessNodeProps["value"] {
  if (!value) return undefined;
  const out: NonNullable<AccessNodeProps["value"]> = {};
  for (const key of ["min", "max", "now"] as const) {
    const number = value[key];
    if (typeof number === "number" && Number.isFinite(number)) out[key] = number;
  }
  if (typeof value.text === "string" && value.text !== "") out.text = value.text;
  return Object.keys(out).length > 0 ? out : undefined;
}

/** Whether any accessibility prop is set (most nodes set none). */
export function saysAccess(props: AccessibilityProps): boolean {
  return (
    props.accessibilityRole !== undefined ||
    props.accessibilityLabel !== undefined ||
    props.accessibilityState !== undefined ||
    props.accessibilityValue !== undefined ||
    props.accessibilityLiveRegion !== undefined ||
    props.accessibilityLabelledBy !== undefined ||
    props.accessibilityDescribedBy !== undefined ||
    props.accessibilityControls !== undefined
  );
}

/** The accessibility props as the host takes them; undefined when there are none. */
export function accessOf(props: AccessibilityProps): AccessNodeProps | undefined {
  if (!saysAccess(props)) return undefined;
  const state = props.accessibilityState ?? {};
  const said: AccessNodeProps = {
    role: props.accessibilityRole,
    label: props.accessibilityLabel,
    selected: flag(state.selected),
    checked: tristate(state.checked),
    pressed: tristate(state.pressed),
    expanded: flag(state.expanded),
    disabled: flag(state.disabled),
    invalid: flag(state.invalid),
    required: flag(state.required),
    readonly: flag(state.readonly),
    multiselectable: flag(state.multiselectable),
    orientation:
      state.orientation === "horizontal" || state.orientation === "vertical"
        ? state.orientation
        : undefined,
    value: valueOf(props.accessibilityValue),
    live:
      props.accessibilityLiveRegion === "polite" || props.accessibilityLiveRegion === "assertive"
        ? props.accessibilityLiveRegion
        : undefined,
    labelledBy: names(props.accessibilityLabelledBy),
    describedBy: names(props.accessibilityDescribedBy),
    controls: names(props.accessibilityControls),
  };
  // Only what is said, in this order: a head written from the same props is the same text.
  const access = Object.fromEntries(
    Object.entries(said).filter(([, value]) => value !== undefined),
  ) as AccessNodeProps;
  return Object.keys(access).length > 0 ? access : undefined;
}
