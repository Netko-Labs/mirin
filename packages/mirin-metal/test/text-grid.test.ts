import { expect, test } from "bun:test";
import { createElement, useState } from "react";
import { TextGrid, View } from "../src/components.ts";
import { parseNativeEvent } from "../src/host.ts";
import { render } from "../src/render.ts";
import type { NativeEvent, NativeTransport, TextGridSpan } from "../src/types.ts";

/** A host that takes patches, and what it was sent. */
function patchingHost(): NativeTransport & { sent: string[] } {
  const sent: string[] = [];
  return {
    sent,
    send: (treeJson) => void sent.push(treeJson),
    onEvent: (listener: (event: NativeEvent) => void) =>
      listener({ type: "protocol", nodeId: "root", patches: 1, textGrid: true }),
    onClose() {},
    simulate() {},
    close() {},
  };
}

const CELL = { columns: 4, cellWidth: 8.4, cellHeight: 18, fontSize: 14 };
const nextCommit = () => Bun.sleep(25);

test("a grid is one node with its spans as the host names them", async () => {
  const host = patchingHost();
  const root = render(
    createElement(
      View,
      null,
      createElement(TextGrid, {
        ...CELL,
        color: "#ffffff",
        lines: [
          [
            { x: 0, width: 2, text: "ls", backgroundColor: "#112233", bold: true, italic: false },
            { x: 2.9, width: 2, text: "日", underline: "curly", lineThrough: true, opacity: 0.5 },
          ],
          [],
        ],
      }),
    ),
    host,
  );
  await nextCommit();
  const { children } = JSON.parse(host.sent.at(-1) ?? "");
  expect(children).toHaveLength(1);
  expect(children[0].type).toBe("textgrid");
  const { id: _, ...props } = children[0].props;
  expect(props).toEqual({
    columns: 4,
    cellWidth: 8.4,
    cellHeight: 18,
    size: 14,
    color: "#ffffff",
    lines: [
      [
        { x: 0, width: 2, text: "ls", background: "#112233", bold: true },
        { x: 2, width: 2, text: "日", underline: "curly", lineThrough: true, opacity: 0.5 },
      ],
      [],
    ],
  });
  root.unmount();
});

test("the renderer writes styled spans in the compact grid field order", async () => {
  const host = patchingHost();
  const span: TextGridSpan = {
    opacity: 0.6,
    underline: "dotted",
    lineThrough: true,
    underlineColor: "#fff",
    italic: true,
    bold: true,
    backgroundColor: "#000",
    color: "#abc",
    text: '"ok"',
    width: 4,
    x: 0,
  };
  const grid = createElement(TextGrid, { ...CELL, opacity: 0.8, lines: [[span]] });
  const root = render(createElement(View, null, grid), host);
  try {
    await nextCommit();
    const { children } = JSON.parse(host.sent.at(-1) ?? "");
    const props = children[0].props;
    expect(JSON.stringify(props.lines[0][0])).toBe(
      String.raw`{"x":0,"width":4,"text":"\"ok\"","color":"#abc","background":"#000","bold":true,"italic":true,"underline":"dotted","underlineColor":"#fff","lineThrough":true,"opacity":0.6}`,
    );
    expect(Object.keys(props)).toEqual([
      "id",
      "columns",
      "cellWidth",
      "cellHeight",
      "lines",
      "size",
      "opacity",
    ]);
  } finally {
    root.unmount();
  }
});

test("a dense grid preserves row order and independent styles around empty rows", async () => {
  const host = patchingHost();
  const line = Array.from({ length: 172 }, (_, x) => ({
    x,
    width: 1,
    text: String(x % 10),
    ...(x % 2 === 0 ? { bold: true, color: "#aaddff" } : {}),
  }));
  const lines = [line, [], line.slice(19, 24), line];
  const root = render(
    createElement(View, null, createElement(TextGrid, { ...CELL, columns: 172, lines })),
    host,
  );
  await nextCommit();
  const { children } = JSON.parse(host.sent.at(-1) ?? "");
  expect(children[0].props.lines).toEqual(lines);
  root.unmount();
});

test("a grid a row sends only the row that changed", async () => {
  const still: TextGridSpan[][] = [[{ x: 0, width: 4, text: "same" }]];
  let type: (text: string) => void = () => {};
  function Screen() {
    const [text, setText] = useState("a");
    type = setText;
    const typed = [[{ x: 0, width: 1, text }]];
    return createElement(
      View,
      null,
      createElement(TextGrid, { ...CELL, lines: still }),
      createElement(TextGrid, { ...CELL, lines: typed }),
    );
  }
  const host = patchingHost();
  const root = render(createElement(Screen), host);
  await nextCommit();
  host.sent.length = 0;
  type("b");
  await nextCommit();
  const patch = host.sent.join("");
  expect(patch).toContain('"text":"b"');
  expect(patch).not.toContain("same");
  root.unmount();
});

test("the host's word is parsed", () => {
  const line = '{"type":"protocol","nodeId":"root","patches":1,"textGrid":true}';
  expect(parseNativeEvent(line)).toEqual({
    type: "protocol",
    nodeId: "root",
    patches: 1,
    textGrid: true,
  });
});
