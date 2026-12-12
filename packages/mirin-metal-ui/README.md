# @mirinjs/metal-ui (alpha)

Behaviors without a look for [mirin](https://github.com/Netko-Labs/mirin)
Metal apps: menus, dialogs, selects, sliders, lists, forms and more as
unstyled parts. They own focus, keys, layers, placement, selection and
accessibility; you draw them, with style objects, Tailwind classes, or both.
The model is [UI SDK](https://ui-sdk.dev)'s (a primitive is options, state,
an api and parts), written for Metal's view tree.

```tsx
import { LayerHost, Menu, ThemeProvider, useTheme } from "@mirinjs/metal-ui";
import { Text } from "@mirinjs/metal";

function FileMenu() {
  const t = useTheme();
  return (
    <Menu.Root>
      <Menu.Trigger style={({ pressed }) => ({ padding: 8, opacity: pressed ? 0.8 : 1 })}>
        <Text>File</Text>
      </Menu.Trigger>
      <Menu.Content style={{ padding: 4, borderRadius: t.radius.md, backgroundColor: t.color.popover }}>
        <Menu.Item value="open" onSelect={openFile}
          style={({ highlighted }) => ({ padding: 6, backgroundColor: highlighted ? t.color.accent : undefined })}>
          <Text>Open…</Text>
        </Menu.Item>
      </Menu.Content>
    </Menu.Root>
  );
}

<ThemeProvider><LayerHost><FileMenu /></LayerHost></ThemeProvider>
```

## Entry points

| Import | Contents |
| --- | --- |
| `@mirinjs/metal-ui` | the parts, `LayerHost`, `ThemeProvider`, `useTheme` |
| `@mirinjs/metal-ui/behaviors` | behavior hooks for plain views (`useLayer`, `usePosition`, `useRoving`, …) |
| `@mirinjs/metal-ui/kernel` | `definePrimitive`, `createParts`, `createHook` |
| `@mirinjs/metal-ui/tailwind` | `TailwindStyles` (parts take `className`), `tw()` |
| `@mirinjs/metal-ui/icons` | lucide icons under their lucide-react names |

Parts: Button, Toggle, Switch, Checkbox, RadioGroup, Slider, Tabs,
Collapsible, Select, Listbox, Combobox, Menu, ContextMenu, Popover, Tooltip,
Dialog, Field, Form, Input, Textarea, Toast. Each file in `src/parts/`
starts with its use.

## Styling

Every part takes `style` and `className`, each a value or a function of its
state, and `children` as a node or a function of state. The order is the
behavior's style, then classes, then `style`. With `<TailwindStyles>`
mounted, variants read the part's attributes:
`data-[state=checked]:bg-primary`, `data-[highlighted]:bg-accent`.

```tsx
<Switch.Root className="h-5 w-9 rounded-full bg-input data-[state=checked]:bg-primary">
  <Switch.Thumb className="size-4 rounded-full bg-background data-[state=checked]:ml-4" />
</Switch.Root>
```

## Limits

Popups stay inside the window. No open or close animation yet. Long lists
are not virtualized. No right-to-left mirroring. No two-dimensional arrow
keys. A disabled or read-only `Input` writes its value back over an edit
(Metal's `TextInput` can't be made read-only yet). On Metal, Tailwind has no
`peer-*`, `even:`/`odd:` or descendant selectors, `hover:` sets only the
background, and there are no transitions, transforms or `ring-*`.

## Run and test

```sh
cargo build --manifest-path crates/mirin-metal/Cargo.toml --locked --release --bin mirin-metal-host
cd packages/mirin-metal-ui && bun gallery/main.tsx    # every part, styled both ways
bun test                                              # behaviors and parts on a fake transport
```

See `docs/metal.md` §2b for the design and `docs/api-design.md` for the API.
