# Building UI with @mirinjs/metal-ui

Metal apps render React as native GPU UI through `@mirinjs/metal`.
`@mirinjs/metal-ui` supplies focus management, keyboard controls, popup
placement, selection, forms and accessibility. Pick a part for its behavior,
then style it with objects, Tailwind classes or both.

## Set up once

```tsx
import { LayerHost, ThemeProvider } from "@mirinjs/metal-ui";
import { TailwindStyles } from "@mirinjs/metal-ui/tailwind";
import type { ReactElement, ReactNode } from "react";

function Providers({ children }: { children: ReactNode }): ReactElement {
  return (
    <ThemeProvider mode="light">
      <LayerHost>
        <TailwindStyles>{children}</TailwindStyles>
      </LayerHost>
    </ThemeProvider>
  );
}
```

Wrap the root of each window in `Providers`. Without `LayerHost`, popups
render in place and a parent can clip them. `TailwindStyles` is optional
when you use only style objects. Pass custom `tokens` to `ThemeProvider`
to set your colors, typography and spacing.

## Which part

| You need | Use |
| --- | --- |
| a button / an on-off button | `Button` / `Toggle` |
| on-off setting | `Switch.Root` + `Switch.Thumb` |
| tick / one of a few | `Checkbox.Root` + `Indicator` / `RadioGroup.Root` + `Item` + `Indicator` |
| a value on a range | `Slider.Root` + `Track` + `Range` + `Thumb` |
| one of many, from a button | `Select` (pass `items` for labels and arrow keys on the closed trigger) |
| type to filter, then choose | `Combobox` (you filter; it handles keys and the list) |
| a list to choose in place | `Listbox` (`selectionMode="multiple"` for ⇧ and ❖ selection) |
| commands from a button / a right-click | `Menu` / `ContextMenu` |
| floating content / a tip / a modal | `Popover` / `Tooltip` / `Dialog` |
| pages / a section that opens | `Tabs` / `Collapsible` |
| text entry, labels, errors, submit | `Input`, `Textarea`, `Field`, `Form` |
| a passing notice | `toast()` + `Toast.Region` |

See [the parts directory](../../packages/mirin-metal-ui/src/parts) for the
options each root accepts. Common options include `value` / `defaultValue` /
`onValueChange`, `open` / `defaultOpen` / `onOpenChange`, `checked` /
`onCheckedChange`, `disabled`. Change callbacks get `(value, { reason })`.

## Styling a part

Pass `style` and `className` as values or functions of the part’s state.
Parts that render a view also accept `children` as a node or a function of state.

```tsx
import { Switch, useTheme } from "@mirinjs/metal-ui";
import { type ReactElement, useState } from "react";

function Alerts(): ReactElement {
  const t = useTheme();
  const [on, setOn] = useState(false);
  return (
    <Switch.Root
      accessibilityLabel="Alerts"
      checked={on}
      onCheckedChange={setOn}
      style={({ checked, pressed }) => ({
        width: 36, height: 20, borderRadius: 10, padding: 2,
        backgroundColor: checked ? t.color.primary : t.color.input,
        opacity: pressed ? 0.85 : 1,
      })}
    >
      <Switch.Thumb style={({ checked }) => ({
        width: 16, height: 16, borderRadius: 8,
        backgroundColor: t.color.background, marginLeft: checked ? 16 : 0,
      })} />
    </Switch.Root>
  );
}
```

An uncontrolled switch can use classes to style the checked state.

```tsx
import { Switch } from "@mirinjs/metal-ui";

<Switch.Root
  accessibilityLabel="Alerts"
  className="h-5 w-9 p-0.5 rounded-full bg-input data-[state=checked]:bg-primary"
>
  <Switch.Thumb className="size-4 rounded-full bg-background data-[state=checked]:ml-4" />
</Switch.Root>
```

- Metal applies the behavior's style first, then `className`, then `style`.
- Controls expose `pressed`, `hovered`, `focused` and `focusVisible`. Use
  `focusVisible` for the focus ring shown after keyboard navigation.
- Tailwind variants can match the attributes a part exposes, including
  `data-state` (`open|closed`, `checked|unchecked|indeterminate`, `on|off`,
  `active|inactive`), `data-disabled`, `data-pressed`, `data-highlighted`,
  `data-selected`, `data-focused`, `data-invalid`, `data-side`, `data-align`,
  `data-orientation` and `data-slot` (`switch`, `switch-thumb`).
- The Tailwind translator skips `peer-*`, `even:`, `odd:`, descendant
  selectors, transitions, transforms and `ring-*`. Use `focusRingColor` for
  the ring. Each view supports a single corner radius.
- `hover:` only sets the background. Use `hoverBackgroundColor` or
  `hover:bg-*` for same-frame feedback. A style function waits for a round
  trip through Bun.
- Put `<Text>` inside a view and use `useTheme()` tokens to style it.

## Building custom controls

### Hooks on plain views

Use hooks to combine individual behaviors. Here `useAnchor` tracks the
trigger, `useLayer` handles dismissal and focus recovery, `usePosition`
places the popup and `useRoving` manages keyboard navigation.

```tsx
import { Text, View } from "@mirinjs/metal";
import {
  type RovingItem, useAnchor, useControllable, useLayer, usePosition, useRoving,
} from "@mirinjs/metal-ui/behaviors";
import type { ReactElement } from "react";

function Popup({ items }: { items: RovingItem[] }): ReactElement {
  const [open, setOpen] = useControllable({ defaultValue: false });
  const anchor = useAnchor();
  const layer = useLayer({ open, onDismiss: () => setOpen(false), returnFocusTo: anchor.handle });
  const place = usePosition({ anchor: anchor.bounds, side: "bottom", align: "start" });
  const roving = useRoving({ items, active: open, initialFocus: "first" });

  return (
    <View>
      <View {...anchor.props} focusable onPress={() => setOpen(!open)}>
        <Text>Options</Text>
      </View>
      {open && layer.portal(
        <View
          {...layer.props}
          {...place.props}
          {...roving.groupProps}
          onWindowKeyDown={(event) => {
            if (!roving.onKey(event)) layer.props.onWindowKeyDown(event);
          }}
          style={place.style}
        >
          {items.map((item) => (
            <View key={item.key} {...roving.itemProps(item.key)}>
              <Text>{item.label}</Text>
            </View>
          ))}
        </View>,
      )}
    </View>
  );
}
```

### A reusable primitive

Build a primitive to expose `style` and `className` functions along with
`data-*` attributes.

```ts
import { createParts, definePrimitive } from "@mirinjs/metal-ui/kernel";

interface SegmentedOptions {
  value?: string;
  defaultValue?: string;
  onValueChange?: (value: string) => void;
}

export const segmented = definePrimitive({
  name: "segmented",
  options: { value: "string", defaultValue: "string", onValueChange: "callback" },
  state: (o: SegmentedOptions) => ({ value: o.value ?? o.defaultValue ?? null }),
  sync: (o) => (o.value === undefined ? {} : { value: o.value }),
  api: (ctx) => ({ select: (v: string) => ctx.change("value", v, { reason: "press" }) }),
}).parts(
  {
    root: () => ({ props: { focusGroup: true, selectsOnFocus: true, accessibilityRole: "radiogroup" } }),
    item: (s, api, o: { value: string }) => ({
      props: {
        focusable: true,
        onPress: () => api.select(o.value),
        accessibilityRole: "radio",
        accessibilityState: { checked: s.value === o.value },
      },
      data: { state: s.value === o.value ? "on" : "off" },
      control: {},
    }),
  },
  { item: ["value"] },
);
export const Segmented = createParts(segmented); // <Segmented.Root>, <Segmented.Item value="a">
```

- `options` lists every option the root takes, so the rest go to its view.
- `sync` returns what the app controls. `ctx.change(key, value)` calls
  `on<Key>Change` and keeps the value unless controlled.
- A part function returns `props` (Metal props), `data` (attributes), `state`
  (extra state for its style), `control: {}` (track pressed/hovered/focused),
  `element: "none" | "hidden"`, `wrap` (portal or provider), `as` (render
  another component), `append`, `content` (default children).
- Part functions run during render and may call hooks, like components.

## Rules that keep behaviors correct

- **Find items by key.** A press can arrive after its list changed. Look up
  the key and ignore events for removed items.
- **Let the host handle navigation.** The host handles arrows inside a
  `focusGroup`, Tab, Space and Enter. Only the last view with
  `onWindowKeyDown` in the tree receives unhandled window keys. Adding a
  handler can block app shortcuts. Layers register one while open, and a
  `Listbox` registers one for typeahead.
- **Use measured sizes.** `usePosition` keeps a popup invisible until layout
  reports its size.
- **Keep behavior props intact.** Parts own `focusable`, `focusGroup`,
  `selectsOnFocus`, `focusTrap`, `occlude` and `onWindowKeyDown`. When event
  handlers compose, yours runs first and can call `event.preventDefault()`
  on an object event.

## Known limits

Popups stay inside the window. Parts lack open and close animations, list
virtualization, right-to-left mirroring and two-dimensional arrow navigation.

Disabled and read-only `Input` and `Textarea` controls use the native
`TextInput.readOnly` flag, including when inherited from `Field.Root`.
A disabled `Combobox` also protects its input. The current host preserves
selection and copying for ordinary text. With an older host these controls
show static text without selection. Secure fields stay masked.

## Verify

From the repository root, run the headless tests and start the gallery
on a machine with a graphical session.

```sh
bun test packages/mirin-metal-ui/test
cargo build --manifest-path crates/mirin-metal/Cargo.toml --release --bin mirin-metal-host
bun packages/mirin-metal-ui/gallery/main.tsx
```

Use the [headless test harness](../../packages/mirin-metal-ui/test/harness.ts)
to mount a component and simulate input with `press`, `pointer`, `hover`,
`type`, `key`, `submit`, `windowKey` and `layout`. Check visible text with
`hasText` or `texts` and inspect the props the host receives.
