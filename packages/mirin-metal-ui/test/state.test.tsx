import { describe, expect, test } from "bun:test";
import { Text, View } from "@mirinjs/metal";
import { useControllableState } from "../src/lib/state.ts";
import { mount } from "./harness.ts";

describe("useControllableState", () => {
  test("two sets before a render: the second is compared with the first", async () => {
    let set: (next: boolean) => void = () => {};
    const seen: boolean[] = [];
    function Probe() {
      const [open, setOpen] = useControllableState({
        defaultProp: false,
        onChange: (value: boolean) => seen.push(value),
      });
      set = setOpen;
      return (
        <View>
          <Text>{open ? "open" : "closed"}</Text>
        </View>
      );
    }
    const h = await mount(<Probe />);
    // A hover in and out, read from one chunk of the host's events.
    set(true);
    set(false);
    await Bun.sleep(30);
    expect(seen).toEqual([true, false]);
    expect(h.hasText("closed")).toBe(true);
  });
});
