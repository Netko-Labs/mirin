# Building UI with @mirinjs/metal-ui

Metal apps render React as native GPU UI (`@mirinjs/metal`: `View`, `Text`,
`TextInput`, …). `@mirinjs/metal-ui` gives them **behaviors without a look**:
focus, keys, layers, placement, selection, forms, accessibility. You build the
look on top, with style objects, Tailwind classes, or both. Nothing in
metal-ui paints.

Read this before writing a Metal component. The most common mistake is
rebuilding a behavior by hand (a menu's keys, a popup's placement, a dialog's
focus trap) that a part already does correctly.

## Set up once

```tsx
import { LayerHost, ThemeProvider } from "@mirinjs/metal-ui";
import { TailwindStyles } from "@mirinjs/metal-ui/tailwind"; // only if you use className

<ThemeProvider mode="light">        {/* tokens; pass your own `tokens` for a brand */}
  <LayerHost>                        {/* the window layer popups, menus, dialogs, toasts go into */}
    <TailwindStyles>                 {/* lets parts take className */}
      <App />
    </TailwindStyles>
  </LayerHost>
</ThemeProvider>
```

Without `LayerHost`, popups render in place and get clipped by their parents.

## Which part

| You need | Use |
| --- | --- |
| a button / an on-off button | `Button` / `Toggle` |
| on-off setting | `Switch.Root` + `Switch.Thumb` |
| tick / one of a few | `Checkbox.Root` + `Indicator` / `RadioGroup.Root` + `Item` + `Indicator` |
| a value on a range | `Slider.Root` + `Track` + `Range` |
| one of many, from a button | `Select` (pass `items` for labels and arrow keys on the closed trigger) |
| type to filter, then choose | `Combobox` (you filter; it handles keys and the list) |
| a list to choose in place | `Listbox` (`selectionMode="multiple"` for ⇧ and ❖ selection) |
| commands from a button / a right-click | `Menu` / `ContextMenu` |
| floating content / a tip / a modal | `Popover` / `Tooltip` / `Dialog` |
| pages / a section that opens | `Tabs` / `Collapsible` |
| text entry, labels, errors, submit | `Input`, `Textarea`, `Field`, `Form` |
| a passing notice | `toast()` + `Toast.Region` |

Every part's root takes the options in its file's doc comment
(`src/parts/<name>.ts`), with the usual React names: `value` / `defaultValue` /
`onValueChange`, `open` / `defaultOpen` / `onOpenChange`, `checked` /
`onCheckedChange`, `disabled`. Change callbacks get `(value, { reason })`.

## Styling a part

Every part takes `style` and `className`, each a value **or a function of the
part's state**, plus `children` as a node or a function of state.

```tsx
const t = useTheme();
<Switch.Root
  checked={on}
  onCheckedChange={setOn}
  style={({ checked, pressed, focusVisible }) => ({
    width: 36, height: 20, borderRadius: 10, padding: 2,
    backgroundColor: checked ? t.color.primary : t.color.input,
    opacity: pressed ? 0.85 : 1,
  })}
>
  <Switch.Thumb style={({ checked }) => ({ width: 16, height: 16, borderRadius: 8, marginLeft: checked ? 16 : 0 })} />
</Switch.Root>

<Switch.Root className="h-5 w-9 rounded-full bg-input data-[state=checked]:bg-primary">
  <Switch.Thumb className="size-4 rounded-full bg-background data-[state=checked]:ml-4" />
</Switch.Root>
```

- Order: the behavior's own style, then `className`, then `style` (style wins).
- State every control has: `pressed`, `hovered`, `focused`, `focusVisible`
  (the keyboard put focus there: draw your focus look on this, not `focused`).
- Attributes for Tailwind variants: `data-state` (`open|closed`,
  `checked|unchecked|indeterminate`, `on|off`, `active|inactive`),
  `data-disabled`, `data-pressed`, `data-highlighted`, `data-selected`,
  `data-focused`, `data-invalid`, `data-side`, `data-align`, `data-orientation`,
  `data-slot` (`switch`, `switch-thumb`).
- Tailwind limits on Metal: no `peer-*`, `even:`/`odd:` or descendant selectors;
  `hover:` sets the background only; no transitions, transforms or `ring-*`
  (set `focusRingColor` instead); one radius per view.
- Prefer host-drawn looks for hover and press: `hoverBackgroundColor`
  (`hover:bg-*`) changes in the same frame; a style function waits a round
  trip through Bun.
- Text: parts are views; put `<Text>` inside and style it yourself, or read
  `useTheme()` tokens.

## Something no part covers

Compose behaviors. Two ways, same behaviors underneath.

**Hooks on plain views**, for a component used in one app:

```tsx
import { useAnchor, useControllable, useLayer, usePosition, useRoving } from "@mirinjs/metal-ui/behaviors";
```

Each hook returns props to spread on a `View` (`anchor.props`, `layer.props`,
`place.props`, `roving.groupProps`, `roving.itemProps(key)`), plus state:

```tsx
const [open, setOpen] = useControllable({ defaultValue: false });
const anchor = useAnchor();
const layer = useLayer({ open, onDismiss: () => setOpen(false), returnFocusTo: anchor.handle });
const place = usePosition({ anchor: anchor.bounds, side: "bottom", align: "start" });
const roving = useRoving({ items, active: open, initialFocus: "first" });

<View {...anchor.props} focusable onPress={(e) => { if (e.bounds) anchor.set(e.bounds); setOpen(!open); }} />
{open && layer.portal(
  <View {...layer.props} {...place.props} {...roving.groupProps} style={place.style}>
    {items.map((item) => <View key={item.key} {...roving.itemProps(item.key)} />)}
  </View>,
)}
```

**A primitive**, for a reusable component that takes `style`/`className`
functions and exposes `data-*` attributes:

```ts
import { createParts, definePrimitive } from "@mirinjs/metal-ui/kernel";

export const segmented = definePrimitive({
  name: "segmented",
  options: { value: "string", defaultValue: "string", onValueChange: "callback" },
  state: (o: { value?: string; defaultValue?: string }) => ({ value: o.value ?? o.defaultValue ?? null }),
  sync: (o) => (o.value === undefined ? {} : { value: o.value }),
  api: (ctx) => ({ select: (v: string) => ctx.change("value", v, { reason: "press" }) }),
}).parts(
  {
    root: () => ({ props: { focusGroup: true, selectsOnFocus: true, accessibilityRole: "radiogroup" } }),
    item: (s, api, o: { value: string }) => ({
      props: { focusable: true, onPress: () => api.select(o.value), accessibilityState: { checked: s.value === o.value } },
      data: { state: s.value === o.value ? "on" : "off" },
      control: {},
    }),
  },
  { item: ["value"] },
);
export const Segmented = createParts(segmented); // <Segmented.Root>, <Segmented.Item value="a">
```

- `options` lists every option the root takes, so the rest go to its view.
- `sync` returns what the app controls; `ctx.change(key, value)` calls
  `on<Key>Change` and keeps the value unless controlled.
- A part function returns `props` (Metal props), `data` (attributes), `state`
  (extra state for its style), `control: {}` (track pressed/hovered/focused),
  `element: "none" | "hidden"`, `wrap` (portal or provider), `as` (render
  another component), `append`, `content` (default children).
- Part functions run during render and may call hooks, like components.

## Rules that keep behaviors correct

- **Find items by key, never by index.** Events reach Bun a round trip late: a
  press can arrive after its list changed. Look the key up and ignore what's gone.
- **Don't fight the host's keyboard.** Arrows inside a `focusGroup`, Tab, Space
  and Enter are the host's. Window keys (`onWindowKeyDown`) go only to the *last*
  view in the tree that has the handler: adding one takes window keys from the
  app's own shortcuts while it's mounted. Layers have one while open; a
  `Listbox` only with `typeahead`.
- **Sizes come after layout.** Use `usePosition` (it draws a popup invisible
  until measured) instead of reading a size and placing in the same render.
- **Don't override behavior props.** `focusable`, `focusGroup`, `focusTrap`,
  `occlude` and `onWindowKeyDown` from a behavior win over the app's. Handlers
  compose: yours runs first and may call `event.preventDefault()`.

## Known limits

Popups stay inside the window. No open/close animation yet. Long lists are not
virtualized. No right-to-left mirroring. No two-dimensional arrow keys. A
`TextInput` can't be made read-only (a disabled `Input` writes its value back).

## Verify

```bash
cd packages/mirin-metal-ui && bun test           # behaviors and parts on a fake transport
bun gallery/main.tsx                              # every part, both looks, on a real host
```

Test your component with the same harness (`test/harness.ts`: `mount`,
`press`, `pointer`, `hover`, `type`, `key`, `submit`, `windowKey`, `layout`):
assert on what the user would see (`hasText`, `texts`) and on the props the
host gets, not on internal state.
