import { expect, test } from "bun:test";
import { createElement, useState } from "react";
import { Text } from "../src/components.ts";
import { withoutUserTiming } from "../src/lib/user-timing.ts";
import { render } from "../src/render.ts";

const nextCommit = () => Bun.sleep(25);

test("React's development build leaves no measure behind a render", async () => {
  let draw: (count: number) => void = () => {};
  function Count() {
    const [count, setCount] = useState(0);
    draw = setCount;
    return createElement(Text, null, String(count));
  }
  performance.measure("the app's own");
  const before = performance.getEntriesByType("measure").length;
  const root = render(createElement(Count), {
    send() {},
    onEvent() {},
    onClose() {},
    simulate() {},
    close() {},
  });
  for (let count = 1; count <= 5; count += 1) {
    await nextCommit();
    draw(count);
  }
  await nextCommit();
  root.unmount();
  expect(performance.getEntriesByType("measure")).toHaveLength(before);
  expect(performance.getEntriesByName("the app's own")).toHaveLength(1);
  performance.clearMeasures("the app's own");
});

test("console.timeStamp is hidden only while it runs, and back though it throws", () => {
  const timeStamp = console.timeStamp;
  expect(withoutUserTiming(() => typeof console.timeStamp)).toBe("undefined");
  expect(console.timeStamp).toBe(timeStamp);
  expect(() =>
    withoutUserTiming(() => {
      throw new Error("no");
    }),
  ).toThrow("no");
  expect(console.timeStamp).toBe(timeStamp);
});
