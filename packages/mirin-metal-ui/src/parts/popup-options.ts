/** Options shared by popups and menu primitives. */
import type { Align, Side } from "../behaviors/position.ts";
import type { ChangeDetails } from "../kernel/controllable.ts";

export interface OpenOptions {
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean, details: ChangeDetails) => void;
}

export interface MenuContentOptions {
  side?: Side;
  align?: Align;
  offset?: number;
  /** Where the keyboard starts: the first item (default), an item's value, or none. */
  initialFocus?: "first" | "none" | string;
}

export interface MenuItemOptions {
  value: string;
  /** What typeahead matches; the value when not given. */
  textValue?: string;
  disabled?: boolean;
  /** Chosen: by press, Space or Enter. The menu closes after. */
  onSelect?: (details: ChangeDetails) => void;
}
