/**
 * Choice and form parts on a fake transport: Checkbox, RadioGroup, Tabs,
 * Collapsible, Slider, Listbox, Select, Combobox, Input, Field and Form,
 * and Toast.
 */

import { afterEach, describe, expect, mock, test } from "bun:test";
import { Text, View } from "@mirinjs/metal";
import { useState } from "react";
import { LayerHost } from "../src/behaviors/layer-host.tsx";
import { pressSelect } from "../src/behaviors/selection.ts";
import { keyValues } from "../src/behaviors/slider-math.ts";
import {
  Checkbox,
  Collapsible,
  Combobox,
  createToaster,
  Field,
  Form,
  Input,
  Listbox,
  RadioGroup,
  Select,
  Slider,
  stepHighlight,
  Tabs,
  Textarea,
  Toast,
} from "../src/parts/index.ts";
import { type Harness, mount, type TreeNode } from "./harness.ts";

let mounted: Harness | null = null;
afterEach(() => {
  mounted?.unmount();
  mounted = null;
});
async function open(element: React.ReactElement): Promise<Harness> {
  mounted = await mount(<LayerHost>{element}</LayerHost>);
  return mounted;
}
function find(node: TreeNode | string, id: string | undefined): TreeNode | undefined {
  if (typeof node === "string" || id === undefined) return undefined;
  if (node.props.id === id) return node;
  for (const child of node.children ?? []) {
    const found = find(child, id);
    if (found) return found;
  }
  return undefined;
}
const nodeOf = (h: Harness, testID: string): TreeNode | undefined =>
  find(h.tree(), h.nodeId(testID));

describe("Checkbox", () => {
  test("a press checks; indeterminate becomes checked; the indicator shows when not unchecked", async () => {
    const heard: unknown[] = [];
    const h = await open(
      <Checkbox.Root
        testID="box"
        defaultChecked="indeterminate"
        onCheckedChange={(next) => heard.push(next)}
      >
        <Checkbox.Indicator testID="tick" />
      </Checkbox.Root>,
    );
    expect(h.nodeId("tick")).toBeDefined();
    await h.press("box");
    await h.press("box");
    expect(heard).toEqual([true, false]);
    expect(h.nodeId("tick")).toBeUndefined();
  });

  test("its field's label toggles it; a form submits its value while checked", async () => {
    let submitted: FormData | null = null;
    const h = await open(
      <Form.Root
        onSubmit={(data) => {
          submitted = data;
        }}
      >
        <Field.Root>
          <Field.Label testID="label">
            <Text>Subscribe</Text>
          </Field.Label>
          <Checkbox.Root testID="box" name="news" value="yes" />
        </Field.Root>
        <Form.Submit testID="submit">
          <Text>Save</Text>
        </Form.Submit>
      </Form.Root>,
    );
    await h.press("label");
    await h.press("submit");
    expect((submitted as FormData | null)?.get("news")).toBe("yes");
    await h.press("label");
    await h.press("submit");
    expect((submitted as FormData | null)?.get("news")).toBeNull();
  });
});

describe("RadioGroup", () => {
  test("one Tab stop that chooses as the arrows move; a press chooses; the indicator follows", async () => {
    const h = await open(
      <RadioGroup.Root testID="group" defaultValue="s">
        {["s", "m"].map((size) => (
          <RadioGroup.Item key={size} value={size} testID={size}>
            <RadioGroup.Indicator testID={`dot-${size}`} />
          </RadioGroup.Item>
        ))}
      </RadioGroup.Root>,
    );
    const group = nodeOf(h, "group");
    expect(group?.props.focusGroup).toBe(true);
    expect(group?.props.selectsOnFocus).toBe(true);
    expect(h.nodeId("dot-s")).toBeDefined();
    expect(h.nodeId("dot-m")).toBeUndefined();
    await h.press("m");
    expect(h.nodeId("dot-s")).toBeUndefined();
    expect(h.nodeId("dot-m")).toBeDefined();
  });
});

describe("Tabs and Collapsible", () => {
  test("the chosen tab's panel shows; manual activation leaves selectsOnFocus off", async () => {
    const h = await open(
      <Tabs.Root defaultValue="a" activation="manual">
        <Tabs.List testID="list">
          <Tabs.Trigger value="a" testID="ta">
            <Text>A</Text>
          </Tabs.Trigger>
          <Tabs.Trigger value="b" testID="tb">
            <Text>B</Text>
          </Tabs.Trigger>
        </Tabs.List>
        <Tabs.Content value="a">
          <Text>panel a</Text>
        </Tabs.Content>
        <Tabs.Content value="b">
          <Text>panel b</Text>
        </Tabs.Content>
      </Tabs.Root>,
    );
    expect(nodeOf(h, "list")?.props.selectsOnFocus).toBeUndefined();
    expect(h.hasText("panel a")).toBe(true);
    await h.press("tb");
    expect(h.hasText("panel a")).toBe(false);
    expect(h.hasText("panel b")).toBe(true);
  });

  test("a collapsible's content renders only while open", async () => {
    const h = await open(
      <Collapsible.Root>
        <Collapsible.Trigger testID="more">
          <Text>More</Text>
        </Collapsible.Trigger>
        <Collapsible.Content>
          <Text>details</Text>
        </Collapsible.Content>
      </Collapsible.Root>,
    );
    expect(h.hasText("details")).toBe(false);
    await h.press("more");
    expect(h.hasText("details")).toBe(true);
  });
});

describe("Slider", () => {
  const track = { x: 0, y: 0, width: 200, height: 10 };
  test("a press and drag on the track set it; the release commits once", async () => {
    const changes: number[] = [];
    const commits: number[] = [];
    const h = await open(
      <Slider.Root
        onValueChange={(value) => changes.push(value)}
        onValueCommit={(value) => commits.push(value)}
      >
        <Slider.Track testID="track" style={{ width: 200, height: 10 }}>
          <Slider.Range testID="range" style={({ percent }) => ({ width: `${percent}%` })} />
        </Slider.Track>
      </Slider.Root>,
    );
    await h.pointer("track", "down", 50, 5, track);
    await h.pointer("track", "move", 150, 5, track);
    await h.pointer("track", "up", 150, 5, track);
    expect(changes).toEqual([25, 75]);
    expect(commits).toEqual([75]);
    expect(nodeOf(h, "range")?.props.widthPercent).toBe(0.75);
  });

  test("its key stops step it and commit", async () => {
    const commits: number[] = [];
    const h = await open(
      <Slider.Root defaultValue={0} max={10} onValueCommit={(value) => commits.push(value)} />,
    );
    expect(keyValues({ min: 0, max: 10, step: 1 })).toHaveLength(11);
    await h.press("slider-keys:3");
    expect(commits).toEqual([3]);
  });
});

describe("Listbox", () => {
  test("pressSelect: one, a ⇧ range, a ❖ toggle", () => {
    const order = ["a", "b", "c", "d"];
    const none = { shift: false, control: false, alt: false, super: false };
    const one = pressSelect({ selected: [], anchor: null }, "b", order, "multiple", none);
    expect(one.selected).toEqual(["b"]);
    const range = pressSelect(one, "d", order, "multiple", { ...none, shift: true });
    expect(range.selected).toEqual(["b", "c", "d"]);
    const toggled = pressSelect(range, "c", order, "multiple", { ...none, super: true });
    expect(toggled.selected).toEqual(["b", "d"]);
    expect(pressSelect(toggled, "zzz", order, "multiple", none)).toBe(toggled);
  });

  test("multiple selection with the press's modifiers", async () => {
    const heard: Array<readonly string[]> = [];
    const h = await open(
      <Listbox.Root selectionMode="multiple" onValueChange={(value) => heard.push(value)}>
        {["a", "b", "c"].map((key) => (
          <Listbox.Item key={key} value={key} testID={key}>
            {({ selected }) => <Text>{`${key}${selected ? "+" : ""}`}</Text>}
          </Listbox.Item>
        ))}
      </Listbox.Root>,
    );
    await h.press("a");
    await h.press("c", { shift: true });
    expect(h.texts()).toEqual(["a+", "b+", "c+"]);
    await h.press("b", { super: true });
    expect(h.texts()).toEqual(["a+", "b", "c+"]);
    expect(heard.at(-1)).toEqual(["a", "c"]);
  });
});

describe("Select", () => {
  const Sizes = [
    { value: "s", label: "Small" },
    { value: "m", label: "Medium" },
    { value: "l", label: "Large" },
  ];
  function Example() {
    const [size, setSize] = useState<string>("s");
    return (
      <Select.Root value={size} onValueChange={setSize} items={Sizes}>
        <Select.Trigger testID="trigger">
          <Select.Value placeholder="Size" />
        </Select.Trigger>
        <Select.Content>
          {Sizes.map((s) => (
            <Select.Item key={s.value} value={s.value} textValue={s.label} testID={s.value}>
              {({ selected }) => <Text>{`${s.label}${selected ? " ✓" : ""}`}</Text>}
            </Select.Item>
          ))}
        </Select.Content>
      </Select.Root>
    );
  }

  test("shows the chosen label closed; the arrows' stops step it", async () => {
    const h = await open(<Example />);
    expect(h.hasText("Small")).toBe(true);
    await h.press("select-keys:2");
    expect(h.hasText("Large")).toBe(true);
  });

  test("opens on the chosen option; choosing closes it", async () => {
    const h = await open(<Example />);
    await h.press("trigger");
    expect(h.hasText("Small ✓")).toBe(true);
    await h.press("m");
    expect(h.hasText("Medium ✓")).toBe(false);
    expect(h.texts()).toContain("Medium");
  });
});

describe("Combobox", () => {
  test("stepHighlight stops at the ends and skips disabled", () => {
    const items = [{ key: "a" }, { key: "b", disabled: true }, { key: "c" }];
    expect(stepHighlight(items, null, 1)).toBe("a");
    expect(stepHighlight(items, "a", 1)).toBe("c");
    expect(stepHighlight(items, "c", 1)).toBe("c");
    expect(stepHighlight(items, null, -1)).toBe("c");
  });

  function Example({ onValueChange }: { onValueChange: (value: string) => void }) {
    const [query, setQuery] = useState("");
    const cities = ["Bogotá", "Berlin", "Lima"].filter((city) =>
      city.toLowerCase().startsWith(query.toLowerCase()),
    );
    return (
      <Combobox.Root inputValue={query} onInputValueChange={setQuery} onValueChange={onValueChange}>
        <Combobox.Input testID="input" placeholder="City" />
        <Combobox.Content>
          {cities.map((city) => (
            <Combobox.Item key={city} value={city} testID={city}>
              {({ highlighted }) => <Text>{`${city}${highlighted ? " <" : ""}`}</Text>}
            </Combobox.Item>
          ))}
          <Combobox.Empty>
            <Text>No city</Text>
          </Combobox.Empty>
        </Combobox.Content>
      </Combobox.Root>
    );
  }

  test("typing opens and filters, the arrows move, Return chooses", async () => {
    const chosen = mock((_value: string) => {});
    const h = await open(<Example onValueChange={chosen} />);
    await h.type("input", "b");
    expect(h.hasText("Bogotá <")).toBe(true);
    expect(h.hasText("Lima")).toBe(false);
    await h.key("input", "ArrowDown");
    expect(h.hasText("Berlin <")).toBe(true);
    await h.submit("input", "b");
    expect(chosen.mock.calls[0]?.[0]).toBe("Berlin");
    expect(h.texts()).toContain("Berlin");
    expect(h.hasText("Bogotá")).toBe(false);
  });

  test("a disabled combobox refuses typing", async () => {
    const heard = mock((_text: string) => {});
    const h = await open(
      <Combobox.Root disabled defaultInputValue="Lima" onInputValueChange={heard}>
        <Combobox.Input testID="input" />
        <Combobox.Content />
      </Combobox.Root>,
    );
    await h.type("input", "Limx");
    expect(heard).not.toHaveBeenCalled();
    expect(h.texts()).toContain("Lima");
    expect(h.hasText("Limx")).toBe(false);
  });

  test("nothing matches: Empty shows; Escape closes", async () => {
    const h = await open(<Example onValueChange={() => {}} />);
    await h.type("input", "x");
    expect(h.hasText("No city")).toBe(true);
    await h.key("input", "Escape");
    expect(h.hasText("No city")).toBe(false);
  });
});

describe("Input and forms", () => {
  test("uncontrolled typing; a form submits it; reset puts it back", async () => {
    let submitted: FormData | null = null;
    const h = await open(
      <Form.Root
        onSubmit={(data) => {
          submitted = data;
        }}
      >
        <Input testID="name" name="name" defaultValue="Ada" />
        <Form.Submit testID="submit" />
        <Form.Reset testID="reset" />
      </Form.Root>,
    );
    await h.type("name", "Grace");
    await h.press("submit");
    expect((submitted as FormData | null)?.get("name")).toBe("Grace");
    await h.press("reset");
    expect(h.texts()).toContain("Ada");
  });

  test("disabled and read-only controls request native protection, including inherited flags", async () => {
    const changed = mock(() => {});
    const h = await open(
      <View>
        <Field.Root disabled>
          <Input testID="name" defaultValue="Ada" onValueChange={changed} />
        </Field.Root>
        <Field.Root readOnly>
          <Textarea testID="notes" defaultValue="Notes" onValueChange={changed} />
        </Field.Root>
        <Input testID="direct" readOnly defaultValue="ID" onValueChange={changed} />
        <Combobox.Root disabled defaultInputValue="City" onInputValueChange={changed}>
          <Combobox.Input testID="city" readOnly={false} />
        </Combobox.Root>
      </View>,
    );
    for (const id of ["name", "notes", "direct", "city"]) {
      expect(find(h.tree(), h.nodeId(id))?.props.readOnly).toBe(true);
      await h.type(id, "edit");
    }
    expect(changed).not.toHaveBeenCalled();
    expect(h.texts()).toEqual(["Ada", "Notes", "ID", "City"]);
  });

  test("a field's error shows only while it is invalid", async () => {
    function Example() {
      const [invalid, setInvalid] = useState(false);
      return (
        <View>
          <Field.Root invalid={invalid}>
            <Field.Error>
              <Text>Required</Text>
            </Field.Error>
          </Field.Root>
          <View testID="toggle" onPress={() => setInvalid(true)} />
        </View>
      );
    }
    const h = await open(<Example />);
    expect(h.hasText("Required")).toBe(false);
    await h.press("toggle");
    expect(h.hasText("Required")).toBe(true);
  });
});

describe("Toast", () => {
  test("a toast shows in its region, leaves after its duration, and Close dismisses", async () => {
    const toaster = createToaster();
    const h = await open(
      <Toast.Region toaster={toaster}>
        {(t) => (
          <Toast.Root key={t.id} toast={t} toaster={toaster}>
            <Toast.Title>
              <Text>{t.title}</Text>
            </Toast.Title>
            <Toast.Close testID={`close-${t.id}`} />
          </Toast.Root>
        )}
      </Toast.Region>,
    );
    const first = toaster.add({ title: "Saved", duration: 40 });
    toaster.add({ title: "Copied", duration: Number.POSITIVE_INFINITY, id: "keep" });
    await h.settle();
    expect(h.hasText("Saved")).toBe(true);
    expect(h.hasText("Copied")).toBe(true);
    await Bun.sleep(80);
    await h.settle();
    expect(h.hasText("Saved")).toBe(false);
    expect(first).toBeTruthy();
    await h.press("close-keep");
    expect(h.hasText("Copied")).toBe(false);
  });
});
