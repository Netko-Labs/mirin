/**
 * Every part, styled with style objects and the theme's tokens: the way to
 * use everything Metal can draw. `classes.tsx` is the same page in Tailwind.
 */

import { Text, View } from "@mirinjs/metal";
import { type ReactElement, type ReactNode, useState } from "react";
import {
  Button,
  Checkbox,
  Collapsible,
  Combobox,
  ContextMenu,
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
import { type Tokens, useTheme } from "../src/styling/theme.ts";
import { CITIES, FRUITS, SIZES } from "./data.ts";

function button(t: Tokens, kind: "primary" | "plain" = "plain") {
  return ({ pressed, hovered }: { pressed: boolean; hovered: boolean }) => ({
    height: t.control.height.md,
    paddingHorizontal: 12,
    borderRadius: t.radius.md,
    justifyContent: "center" as const,
    alignItems: "center" as const,
    flexDirection: "row" as const,
    gap: 6,
    borderWidth: kind === "plain" ? 1 : 0,
    borderColor: t.color.border,
    backgroundColor:
      kind === "primary"
        ? t.color.primary
        : hovered || pressed
          ? t.color.accent
          : t.color.background,
    opacity: pressed ? 0.85 : 1,
  });
}

function Label({
  children,
  tone,
}: {
  children: ReactNode;
  tone?: "muted" | "inverse";
}): ReactElement {
  const t = useTheme();
  const color =
    tone === "muted"
      ? t.color.mutedForeground
      : tone === "inverse"
        ? t.color.primaryForeground
        : t.color.foreground;
  return <Text style={{ fontSize: t.font.size.sm, color }}>{children}</Text>;
}

function Section({ title, children }: { title: string; children: ReactNode }): ReactElement {
  const t = useTheme();
  return (
    <View style={{ gap: 8 }}>
      <Text
        style={{ fontSize: t.font.size.xs, fontWeight: "semibold", color: t.color.mutedForeground }}
      >
        {title}
      </Text>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
        {children}
      </View>
    </View>
  );
}

function Panel({ children }: { children: ReactNode }): ReactElement {
  const t = useTheme();
  return (
    <View
      style={{
        padding: 8,
        gap: 2,
        minWidth: 180,
        borderRadius: t.radius.lg,
        borderWidth: 1,
        borderColor: t.color.border,
        backgroundColor: t.color.popover,
        shadow: "md",
      }}
    >
      {children}
    </View>
  );
}

function row(t: Tokens) {
  return ({ highlighted, disabled }: { highlighted?: boolean; disabled?: boolean }) => ({
    height: 28,
    paddingHorizontal: 8,
    borderRadius: t.radius.sm,
    justifyContent: "center" as const,
    backgroundColor: highlighted ? t.color.accent : undefined,
    opacity: disabled ? 0.4 : 1,
  });
}

export function StyledGallery(): ReactElement {
  const t = useTheme();
  const [on, setOn] = useState(true);
  const [volume, setVolume] = useState(40);
  const [size, setSize] = useState<string>("m");
  const [query, setQuery] = useState("");
  const cities = CITIES.filter((city) => city.toLowerCase().startsWith(query.toLowerCase()));
  return (
    <View style={{ gap: 20, padding: 20, backgroundColor: t.color.background }} testID="styled">
      <Section title="Buttons">
        <Button style={button(t, "primary")} onPress={() => toast({ title: "Saved" })}>
          <Label tone="inverse">Save</Label>
        </Button>
        <Button style={button(t)} disabled>
          <Label tone="muted">Disabled</Label>
        </Button>
        <Toggle
          style={({ on: isOn, ...flags }) => ({
            ...button(t)(flags),
            backgroundColor: isOn ? t.color.accent : t.color.background,
          })}
        >
          <Label>B</Label>
        </Toggle>
        <Switch.Root
          checked={on}
          onCheckedChange={setOn}
          style={({ checked }) => ({
            width: 36,
            height: 20,
            borderRadius: 10,
            padding: 2,
            backgroundColor: checked ? t.color.primary : t.color.input,
          })}
        >
          <Switch.Thumb
            style={({ checked }) => ({
              width: 16,
              height: 16,
              borderRadius: 8,
              marginLeft: checked ? 16 : 0,
              backgroundColor: t.color.background,
            })}
          />
        </Switch.Root>
      </Section>

      <Section title="Choices">
        <Checkbox.Root
          defaultChecked
          style={({ checked }) => ({
            width: 16,
            height: 16,
            borderRadius: 4,
            borderWidth: 1,
            borderColor: t.color.primary,
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: checked === true ? t.color.primary : undefined,
          })}
        >
          <Checkbox.Indicator>
            <Label tone="inverse">✓</Label>
          </Checkbox.Indicator>
        </Checkbox.Root>
        <RadioGroup.Root defaultValue="m" style={{ flexDirection: "row", gap: 12 }}>
          {SIZES.map((s) => (
            <RadioGroup.Item
              key={s.value}
              value={s.value}
              style={{ flexDirection: "row", gap: 6, alignItems: "center" }}
            >
              <View
                style={{
                  width: 16,
                  height: 16,
                  borderRadius: 8,
                  borderWidth: 1,
                  borderColor: t.color.primary,
                  alignItems: "center",
                  justifyContent: "center",
                }}
              >
                <RadioGroup.Indicator
                  style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: t.color.primary }}
                />
              </View>
              <Label>{s.label}</Label>
            </RadioGroup.Item>
          ))}
        </RadioGroup.Root>
        <Slider.Root
          value={volume}
          onValueChange={setVolume}
          style={{ width: 160, height: 20, justifyContent: "center" }}
        >
          <Slider.Track style={{ height: 4, borderRadius: 2, backgroundColor: t.color.muted }}>
            <Slider.Range
              style={({ percent }) => ({
                width: `${percent}%`,
                height: 4,
                borderRadius: 2,
                backgroundColor: t.color.primary,
              })}
            />
          </Slider.Track>
        </Slider.Root>
        <Select.Root value={size} onValueChange={setSize} items={SIZES}>
          <Select.Trigger testID="styled-select" style={button(t)}>
            <Select.Value textStyle={{ fontSize: t.font.size.sm, color: t.color.foreground }} />
            <Label tone="muted">▾</Label>
          </Select.Trigger>
          <Select.Content>
            <Panel>
              {SIZES.map((s) => (
                <Select.Item key={s.value} value={s.value} textValue={s.label} style={row(t)}>
                  {({ selected }) => <Label>{`${selected ? "✓ " : "   "}${s.label}`}</Label>}
                </Select.Item>
              ))}
            </Panel>
          </Select.Content>
        </Select.Root>
      </Section>

      <Section title="Tabs and sections">
        <Tabs.Root defaultValue="general" style={{ gap: 8 }}>
          <Tabs.List
            style={{
              flexDirection: "row",
              gap: 4,
              padding: 3,
              borderRadius: t.radius.md,
              backgroundColor: t.color.muted,
            }}
          >
            {["general", "advanced"].map((tab) => (
              <Tabs.Trigger
                key={tab}
                value={tab}
                style={({ active }) => ({
                  paddingHorizontal: 10,
                  height: 26,
                  borderRadius: t.radius.sm,
                  justifyContent: "center",
                  backgroundColor: active ? t.color.background : undefined,
                })}
              >
                <Label>{tab}</Label>
              </Tabs.Trigger>
            ))}
          </Tabs.List>
          <Tabs.Content value="general">
            <Label tone="muted">General settings</Label>
          </Tabs.Content>
          <Tabs.Content value="advanced">
            <Label tone="muted">Advanced settings</Label>
          </Tabs.Content>
        </Tabs.Root>
        <Collapsible.Root style={{ gap: 4 }}>
          <Collapsible.Trigger style={button(t)}>
            <Label>More</Label>
          </Collapsible.Trigger>
          <Collapsible.Content>
            <Label tone="muted">Hidden until asked</Label>
          </Collapsible.Content>
        </Collapsible.Root>
      </Section>

      <Section title="Layers">
        <Menu.Root>
          <Menu.Trigger testID="styled-menu" style={button(t)}>
            <Label>Menu</Label>
          </Menu.Trigger>
          <Menu.Content>
            <Panel>
              {FRUITS.map((fruit) => (
                <Menu.Item
                  key={fruit}
                  value={fruit}
                  textValue={fruit}
                  style={row(t)}
                  disabled={fruit === "Banana"}
                >
                  <Label>{fruit}</Label>
                </Menu.Item>
              ))}
            </Panel>
          </Menu.Content>
        </Menu.Root>
        <ContextMenu.Root>
          <ContextMenu.Trigger
            style={{
              padding: 8,
              borderRadius: t.radius.md,
              borderWidth: 1,
              borderColor: t.color.border,
            }}
          >
            <Label tone="muted">Right-click here</Label>
          </ContextMenu.Trigger>
          <ContextMenu.Content>
            <Panel>
              <ContextMenu.Item value="rename" style={row(t)}>
                <Label>Rename</Label>
              </ContextMenu.Item>
              <ContextMenu.Separator
                style={{
                  height: 1,
                  marginTop: 4,
                  marginBottom: 4,
                  backgroundColor: t.color.border,
                }}
              />
              <ContextMenu.Item value="trash" style={row(t)}>
                <Label>Move to Trash</Label>
              </ContextMenu.Item>
            </Panel>
          </ContextMenu.Content>
        </ContextMenu.Root>
        <Popover.Root>
          <Popover.Trigger style={button(t)}>
            <Label>Popover</Label>
          </Popover.Trigger>
          <Popover.Content>
            <Panel>
              <Label>Anything goes here</Label>
            </Panel>
          </Popover.Content>
        </Popover.Root>
        <Tooltip.Root>
          <Tooltip.Trigger style={button(t)}>
            <Label>Hover me</Label>
          </Tooltip.Trigger>
          <Tooltip.Content
            style={{
              paddingHorizontal: 8,
              paddingVertical: 4,
              borderRadius: t.radius.sm,
              backgroundColor: t.color.primary,
            }}
          >
            <Label tone="inverse">A tip</Label>
          </Tooltip.Content>
        </Tooltip.Root>
        <Dialog.Root>
          <Dialog.Trigger testID="styled-dialog" style={button(t)}>
            <Label>Dialog</Label>
          </Dialog.Trigger>
          <Dialog.Content
            backdropColor="#00000066"
            style={{
              width: 320,
              padding: 16,
              gap: 12,
              borderRadius: t.radius.lg,
              backgroundColor: t.color.background,
            }}
          >
            <Dialog.Title>
              <Label>Delete 3 files?</Label>
            </Dialog.Title>
            <Dialog.Close style={button(t, "primary")}>
              <Label tone="inverse">Cancel</Label>
            </Dialog.Close>
          </Dialog.Content>
        </Dialog.Root>
      </Section>

      <Section title="Forms">
        <Form.Root
          onSubmit={(data) => toast({ title: `Hello ${String(data.get("name") ?? "")}` })}
          style={{ flexDirection: "row", gap: 8, alignItems: "center" }}
        >
          <Field.Root required>
            <Field.Label>
              <Label>Name</Label>
            </Field.Label>
            <Input
              name="name"
              placeholder="Ada"
              style={{
                width: 160,
                height: t.control.height.md,
                padding: 8,
                borderRadius: t.radius.md,
                borderColor: t.color.input,
                color: t.color.foreground,
                placeholderColor: t.color.mutedForeground,
              }}
            />
          </Field.Root>
          <Form.Submit style={button(t, "primary")}>
            <Label tone="inverse">Greet</Label>
          </Form.Submit>
        </Form.Root>
        <Combobox.Root inputValue={query} onInputValueChange={setQuery}>
          <Combobox.Input
            placeholder="City"
            style={{
              width: 160,
              height: t.control.height.md,
              padding: 8,
              borderRadius: t.radius.md,
              borderColor: t.color.input,
              color: t.color.foreground,
              placeholderColor: t.color.mutedForeground,
            }}
          />
          <Combobox.Content>
            <Panel>
              {cities.map((city) => (
                <Combobox.Item key={city} value={city} style={row(t)}>
                  <Label>{city}</Label>
                </Combobox.Item>
              ))}
              <Combobox.Empty>
                <Label tone="muted">No city</Label>
              </Combobox.Empty>
            </Panel>
          </Combobox.Content>
        </Combobox.Root>
        <Listbox.Root
          selectionMode="multiple"
          style={{
            width: 160,
            padding: 4,
            borderRadius: t.radius.md,
            borderWidth: 1,
            borderColor: t.color.border,
          }}
        >
          {FRUITS.map((fruit) => (
            <Listbox.Item
              key={fruit}
              value={fruit}
              style={({ selected, highlighted }) => ({
                ...row(t)({ highlighted }),
                backgroundColor: selected
                  ? t.color.selection
                  : highlighted
                    ? t.color.accent
                    : undefined,
              })}
            >
              <Label>{fruit}</Label>
            </Listbox.Item>
          ))}
        </Listbox.Root>
      </Section>
    </View>
  );
}
