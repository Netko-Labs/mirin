import { expect, spyOn, test } from "bun:test";
import { createElement, type ReactElement } from "react";
import { ScrollView, View } from "../src/components.ts";

test("a host component is the element type itself, which React mounts with no fiber around it", () => {
  const element = createElement(View, { testID: "view" });
  expect(element.type).toBe("mirin-view" as unknown as typeof View);
  expect(element.props).toMatchObject({ testID: "view" });
});

test("a keyed scroll view does not pass React's private key getter to its host", () => {
  const element = createElement(ScrollView, { key: "item", testID: "keyed-view" });
  const errors = spyOn(console, "error").mockImplementation(() => {});
  try {
    const host = ScrollView(element.props) as ReactElement;
    expect(host.key).toBeNull();
    expect(host.props).toMatchObject({ testID: "keyed-view" });
    expect(errors).not.toHaveBeenCalled();
  } finally {
    errors.mockRestore();
  }
});
