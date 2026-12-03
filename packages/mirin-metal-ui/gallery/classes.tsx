/**
 * Every part, styled with Tailwind classes (`<TailwindStyles>` is mounted
 * by `main.tsx`): variants read each part's `data-*` attributes, and
 * `hover:bg-*` is drawn by the host. `styled.tsx` is the same page in style
 * objects.
 */

import { Text, View } from "@mirinjs/metal";
import { type ReactElement, type ReactNode, useState } from "react";
import {
  Button,
  Checkbox,
  Collapsible,
  Combobox,
  Dialog,
  Field,
  Form,
  Input,
  Listbox,
  Menu,
  Popover,
  RadioGroup,
  Select,
  Slider,
  Switch,
  Tabs,
  Toggle,
  Tooltip,
  toast,
} from "../src/parts/index.ts";
import { useTheme } from "../src/styling/theme.ts";
import { tw } from "../src/tailwind/index.tsx";
import { CITIES, FRUITS, SIZES } from "./data.ts";

const BUTTON =
  "h-8 px-3 rounded-md flex-row items-center justify-center gap-1.5 border border-border bg-background hover:bg-accent data-[pressed]:opacity-90 data-[disabled]:opacity-40";
const PRIMARY =
  "h-8 px-3 rounded-md flex-row items-center justify-center bg-primary data-[pressed]:opacity-90";
const PANEL = "p-2 gap-0.5 min-w-44 rounded-lg border border-border bg-popover shadow-md";
const ROW =
  "h-7 px-2 rounded-sm justify-center data-[highlighted]:bg-accent data-[disabled]:opacity-40";
const FIELD =
  "w-40 h-8 px-2 rounded-md border border-input text-sm text-foreground placeholder:text-muted-foreground";

function Words({
  children,
  className = "text-sm text-foreground",
}: {
  children: ReactNode;
  className?: string;
}): ReactElement {
  const t = useTheme();
  return <Text style={tw(className, t).text}>{children}</Text>;
}

function Section({ title, children }: { title: string; children: ReactNode }): ReactElement {
  const t = useTheme();
  return (
    <View style={tw("flex-col gap-2", t).view}>
      <Words className="text-xs font-semibold text-muted-foreground">{title}</Words>
      <View style={tw("flex flex-wrap items-center gap-2", t).view}>{children}</View>
    </View>
  );
}

export function ClassesGallery(): ReactElement {
  const t = useTheme();
  const [size, setSize] = useState<string>("m");
  const [query, setQuery] = useState("");
  const cities = CITIES.filter((city) => city.toLowerCase().startsWith(query.toLowerCase()));
  return (
    <View style={tw("flex-col gap-5 p-5 bg-background", t).view} testID="classes">
      <Section title="Buttons">
        <Button className={PRIMARY} onPress={() => toast({ title: "Saved" })}>
          <Words className="text-sm text-primary-foreground">Save</Words>
        </Button>
        <Button className={BUTTON} disabled>
          <Words className="text-sm text-muted-foreground">Disabled</Words>
        </Button>
        <Toggle className={`${BUTTON} data-[state=on]:bg-accent`}>
          <Words>B</Words>
        </Toggle>
        <Switch.Root
          defaultChecked
          className="w-9 h-5 p-0.5 rounded-full bg-input data-[state=checked]:bg-primary"
        >
          <Switch.Thumb className="size-4 rounded-full bg-background data-[state=checked]:ml-4" />
        </Switch.Root>
      </Section>

      <Section title="Choices">
        <Checkbox.Root
          defaultChecked
          className="size-4 rounded-sm border border-primary items-center justify-center data-[state=checked]:bg-primary"
        >
          <Checkbox.Indicator>
            <Words className="text-xs text-primary-foreground">✓</Words>
          </Checkbox.Indicator>
        </Checkbox.Root>
        <RadioGroup.Root defaultValue="m" className="flex gap-3">
          {SIZES.map((s) => (
            <RadioGroup.Item key={s.value} value={s.value} className="flex items-center gap-1.5">
              <View
                style={
                  tw("size-4 rounded-full border border-primary items-center justify-center", t)
                    .view
                }
              >
                <RadioGroup.Indicator className="size-2 rounded-full bg-primary" />
              </View>
              <Words>{s.label}</Words>
            </RadioGroup.Item>
          ))}
        </RadioGroup.Root>
        <Slider.Root defaultValue={60} className="w-40 h-5 justify-center">
          <Slider.Track className="h-1 rounded-full bg-muted">
            <Slider.Range
              className="h-1 rounded-full bg-primary"
              style={({ percent }) => ({ width: `${percent}%` })}
            />
          </Slider.Track>
        </Slider.Root>
        <Select.Root value={size} onValueChange={setSize} items={SIZES}>
          <Select.Trigger testID="classes-select" className={BUTTON}>
            <Select.Value className="text-sm text-foreground" />
            <Words className="text-sm text-muted-foreground">▾</Words>
          </Select.Trigger>
          <Select.Content className={PANEL}>
            {SIZES.map((s) => (
              <Select.Item key={s.value} value={s.value} textValue={s.label} className={ROW}>
                {({ selected }) => <Words>{`${selected ? "✓ " : "   "}${s.label}`}</Words>}
              </Select.Item>
            ))}
          </Select.Content>
        </Select.Root>
      </Section>

      <Section title="Tabs and sections">
        <Tabs.Root defaultValue="general" className="flex-col gap-2">
          <Tabs.List className="flex gap-1 p-0.5 rounded-md bg-muted">
            {["general", "advanced"].map((tab) => (
              <Tabs.Trigger
                key={tab}
                value={tab}
                className="px-2.5 h-6 rounded-sm justify-center data-[state=active]:bg-background"
              >
                <Words>{tab}</Words>
              </Tabs.Trigger>
            ))}
          </Tabs.List>
          <Tabs.Content value="general">
            <Words className="text-sm text-muted-foreground">General settings</Words>
          </Tabs.Content>
          <Tabs.Content value="advanced">
            <Words className="text-sm text-muted-foreground">Advanced settings</Words>
          </Tabs.Content>
        </Tabs.Root>
        <Collapsible.Root className="flex-col gap-1">
          <Collapsible.Trigger className={BUTTON}>
            <Words>More</Words>
          </Collapsible.Trigger>
          <Collapsible.Content>
            <Words className="text-sm text-muted-foreground">Hidden until asked</Words>
          </Collapsible.Content>
        </Collapsible.Root>
      </Section>

      <Section title="Layers">
        <Menu.Root>
          <Menu.Trigger testID="classes-menu" className={BUTTON}>
            <Words>Menu</Words>
          </Menu.Trigger>
          <Menu.Content className={PANEL}>
            {FRUITS.map((fruit) => (
              <Menu.Item key={fruit} value={fruit} className={ROW} disabled={fruit === "Banana"}>
                <Words>{fruit}</Words>
              </Menu.Item>
            ))}
          </Menu.Content>
        </Menu.Root>
        <Popover.Root>
          <Popover.Trigger className={BUTTON}>
            <Words>Popover</Words>
          </Popover.Trigger>
          <Popover.Content className={PANEL}>
            <Words>Anything goes here</Words>
          </Popover.Content>
        </Popover.Root>
        <Tooltip.Root>
          <Tooltip.Trigger className={BUTTON}>
            <Words>Hover me</Words>
          </Tooltip.Trigger>
          <Tooltip.Content className="px-2 py-1 rounded-sm bg-primary">
            <Words className="text-xs text-primary-foreground">A tip</Words>
          </Tooltip.Content>
        </Tooltip.Root>
        <Dialog.Root>
          <Dialog.Trigger testID="classes-dialog" className={BUTTON}>
            <Words>Dialog</Words>
          </Dialog.Trigger>
          <Dialog.Content
            backdropColor="#00000066"
            className="w-80 p-4 gap-3 rounded-lg bg-background"
          >
            <Dialog.Title>
              <Words className="text-base font-semibold text-foreground">Delete 3 files?</Words>
            </Dialog.Title>
            <Dialog.Close className={PRIMARY}>
              <Words className="text-sm text-primary-foreground">Cancel</Words>
            </Dialog.Close>
          </Dialog.Content>
        </Dialog.Root>
      </Section>

      <Section title="Forms">
        <Form.Root
          onSubmit={(data) => toast({ title: `Hello ${String(data.get("name") ?? "")}` })}
          className="flex items-center gap-2"
        >
          <Field.Root required>
            <Field.Label>
              <Words>Name</Words>
            </Field.Label>
            <Input name="name" placeholder="Ada" className={FIELD} />
          </Field.Root>
          <Form.Submit className={PRIMARY}>
            <Words className="text-sm text-primary-foreground">Greet</Words>
          </Form.Submit>
        </Form.Root>
        <Combobox.Root inputValue={query} onInputValueChange={setQuery}>
          <Combobox.Input placeholder="City" className={FIELD} />
          <Combobox.Content className={PANEL}>
            {cities.map((city) => (
              <Combobox.Item key={city} value={city} className={ROW}>
                <Words>{city}</Words>
              </Combobox.Item>
            ))}
            <Combobox.Empty>
              <Words className="text-sm text-muted-foreground">No city</Words>
            </Combobox.Empty>
          </Combobox.Content>
        </Combobox.Root>
        <Listbox.Root selectionMode="multiple" className="w-40 p-1 rounded-md border border-border">
          {FRUITS.map((fruit) => (
            <Listbox.Item key={fruit} value={fruit} className={`${ROW} data-[selected]:bg-accent`}>
              <Words>{fruit}</Words>
            </Listbox.Item>
          ))}
        </Listbox.Root>
      </Section>
    </View>
  );
}
