import { describe, expect, spyOn, test } from "bun:test";
import { createElement, type ReactNode, Suspense, use } from "react";
import { Text, View } from "../src/components.ts";
import { render } from "../src/render.ts";
import type { NativeEvent, NativeTransport } from "../src/types.ts";

/** A host that keeps the last whole tree and says nothing about patches. */
class WholeTreeHost implements NativeTransport {
  last = "";
  send(line: string): void {
    this.last = line;
  }
  onEvent(_listener: (event: NativeEvent) => void): void {}
  onClose(): void {}
  simulate(): void {}
  close(): void {}
}

function Loaded({ from }: { from: Promise<string> }): ReactNode {
  return createElement(Text, null, use(from));
}

describe("a Suspense boundary", () => {
  test("shows its fallback, then what it waited for", async () => {
    let resolve: (value: string) => void = () => {};
    const from = new Promise<string>((done) => {
      resolve = done;
    });
    const errors: unknown[][] = [];
    const logged = spyOn(console, "error").mockImplementation((...args) => {
      errors.push(args);
    });
    const host = new WholeTreeHost();
    render(
      createElement(
        View,
        null,
        createElement(
          Suspense,
          { fallback: createElement(Text, null, "loading") },
          createElement(Loaded, { from }),
        ),
      ),
      host,
    );
    await Bun.sleep(250);
    expect(host.last).toContain("loading");

    resolve("arrived");
    await Bun.sleep(400);
    // The reveal commit calls the host's unhide: without one it threw, the
    // root unmounted and the window stayed on the fallback.
    logged.mockRestore();
    expect(errors).toEqual([]);
    expect(host.last).toContain("arrived");
    expect(host.last).not.toContain("loading");
  });
});
