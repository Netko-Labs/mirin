import { expect, spyOn, test } from "bun:test";
import { createElement } from "react";
import { View } from "../src/components.ts";

test("a keyed view does not pass React's private key getter to its host", () => {
  const element = createElement(View, { key: "item", testID: "keyed-view" });
  const errors = spyOn(console, "error").mockImplementation(() => {});
  try {
    const host = View(element.props);
    expect(host.key).toBeNull();
    expect(host.props).toMatchObject({ testID: "keyed-view" });
    expect(errors).not.toHaveBeenCalled();
  } finally {
    errors.mockRestore();
  }
});
