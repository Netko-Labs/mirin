import { expect, test } from "bun:test";
import { LookCache } from "../src/lib/look-cache.ts";
import { viewLookJson } from "../src/lib/view-props.ts";
import type { ViewProps } from "../src/types.ts";

function counted() {
  const written: ViewProps[] = [];
  const cache = new LookCache<ViewProps>((props) => {
    written.push(props);
    return viewLookJson(props, {});
  });
  return { written, find: (props: ViewProps) => cache.find(props, props.style), cache };
}

test("nodes that look the same share what was written once, whatever their handlers and test ids", () => {
  const { written, find } = counted();
  const card = (id: number): ViewProps => ({
    testID: `card-${id}`,
    style: { width: 44, backgroundColor: "#18181b" },
    onPress: () => {},
  });
  const looks = [1, 2, 3].map((id) => [find(card(id)), find({ style: { width: 6 } })]);
  expect(written).toHaveLength(2);
  expect(new Set(looks.map(([look]) => look?.text)).size).toBe(1);
  expect(looks[2]?.[0]?.text).toBe(',"width":44,"background":"#18181b","onPress":true');
  expect(looks[2]?.map((look) => look?.isHeard)).toEqual([true, false]);
});

test("a key, a value, a handler or a style more or less is another look", () => {
  const { find } = counted();
  const props: ViewProps[] = [
    { style: { width: 1 } },
    { style: { width: 1, height: 1 } },
    { style: { width: 2 } },
    { style: { width: 1 }, onPress: () => {} },
    { style: { width: 1 }, focusable: true },
    { focusable: true },
    {},
  ];
  const once = props.map((each) => find(each).text);
  expect(new Set(once).size).toBe(props.length);
  expect([...props].reverse().map((each) => find(each).text)).toEqual(once.reverse());
});

test("a style the app changes between two mounts is written as it is then", () => {
  const { find } = counted();
  const style: ViewProps["style"] = { width: 1 };
  expect(find({ style }).text).toBe(',"width":1');
  style.width = 2;
  expect(find({ style }).text).toBe(',"width":2');
  const tracks: `${number}fr`[] = ["1fr"];
  const grid = { style: { display: "grid", gridTemplateColumns: tracks } } as const;
  expect(find(grid).text).toBe(',"grid":true,"gridColumns":["1fr"]');
  tracks.push("2fr");
  expect(find(grid).text).toBe(',"grid":true,"gridColumns":["1fr","2fr"]');
});

test("more looks than are kept, and looks written for another host, are written again", () => {
  const { written, find, cache } = counted();
  const all = Array.from({ length: 100 }, (_, width) => ({ style: { width } }));
  for (let round = 0; round < 2; round += 1) {
    for (const [width, props] of all.entries()) expect(find(props).text).toBe(`,"width":${width}`);
  }
  const before = written.length;
  find(all[99] as ViewProps);
  expect(written).toHaveLength(before);
  cache.clear();
  find(all[99] as ViewProps);
  expect(written).toHaveLength(before + 1);
});
