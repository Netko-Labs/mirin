import { expect, test } from "bun:test";
import { parseNativeEvent } from "../src/host.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

// A translucent 1x1 RGBA PNG.
const pixel =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPgU/jbAAADFwGsNjMyrAAAAABJRU5ErkJggg==";

function recording() {
  const lines: unknown[] = [];
  const channel = desktopChannel((line) => lines.push(JSON.parse(line)));
  return {
    ...channel,
    lines,
    reply(id: number, result: unknown): void {
      channel.receive({ type: "desktop", id, result });
    },
  };
}

test("formatted clipboard commands require explicit host support", async () => {
  const protocol = { type: "protocol", nodeId: "root", patches: 1, desktop: 1 } as const;
  for (const clipboardFormats of [true, false, 1, "true", {}]) {
    const record = { ...protocol, clipboardFormats };
    expect(parseNativeEvent(JSON.stringify(record))).toEqual(
      clipboardFormats === true ? record : protocol,
    );
  }
  const { services, lines, announce } = recording();
  const read = services.readHTML();
  announce(1);
  await expect(read).rejects.toMatchObject({ code: "unsupported" });
  await expect(services.readImage()).rejects.toMatchObject({ code: "unsupported" });
  await expect(services.writeHTML("a", "a")).rejects.toMatchObject({ code: "unsupported" });
  await expect(services.writeImage(Buffer.from(pixel, "base64"))).rejects.toMatchObject({
    code: "unsupported",
  });
  expect(lines).toEqual([]);
});

test("formatted copies snapshot their input and preserve concurrent reads", async () => {
  const { services, lines, announce, reply } = recording();
  const data = new Uint8Array(Buffer.from(pixel, "base64"));
  const image = services.writeImage(data);
  data.fill(0);
  const html = services.writeHTML("<b>抹茶</b>", "抹茶");
  const readImage = services.readImage();
  const readHTML = services.readHTML();
  expect(lines).toEqual([]);
  announce(1, { clipboardFormats: true });
  expect(lines).toEqual([
    { desktop: { id: 1, op: "writeImage", png: pixel } },
    { desktop: { id: 2, op: "writeHtml", html: "<b>抹茶</b>", text: "抹茶" } },
    { desktop: { id: 3, op: "readImage" } },
    { desktop: { id: 4, op: "readHtml" } },
  ]);
  reply(4, "<i>緑</i>");
  reply(3, pixel);
  reply(2, null);
  reply(1, null);
  await expect(image).resolves.toBeUndefined();
  await expect(html).resolves.toBeUndefined();
  expect(await readImage).toEqual(new Uint8Array(Buffer.from(pixel, "base64")));
  expect(await readHTML).toBe("<i>緑</i>");
  const empty = [services.readHTML(), services.readImage()];
  reply(5, null);
  reply(6, null);
  expect(await Promise.all(empty)).toEqual([null, null]);
});

test("clipboard bytes, malformed UTF-8 and replies are validated before use", async () => {
  const { services, lines, announce, reply } = recording();
  announce(1, { clipboardFormats: true });
  for (const [html, text] of [
    ["", ""],
    ["\uD800", "x"],
    ["x", "a\0b"],
    ["x", "é".repeat(524289)],
  ] as const) {
    await expect(services.writeHTML(html, text)).rejects.toMatchObject({ code: "invalid" });
  }
  const corrupt = Buffer.from(pixel, "base64");
  corrupt[45] = 0;
  for (const bytes of [
    new Uint8Array(),
    corrupt,
    corrupt.subarray(0, 8),
    new Uint8Array(8_388_609),
  ]) {
    await expect(services.writeImage(bytes)).rejects.toMatchObject({ code: "invalid" });
  }
  expect(lines).toEqual([]);
  for (const value of [true, 0, "", "a\0b", "\uDC00"]) {
    const read = services.readHTML();
    reply(lines.length, value);
    await expect(read).rejects.toMatchObject({ code: "protocol" });
  }
  for (const value of [
    true,
    [],
    "bogus",
    corrupt.toString("base64"),
    `${pixel}\n`,
    pixel.slice(0, -1),
  ]) {
    const read = services.readImage();
    reply(lines.length, value);
    await expect(read).rejects.toMatchObject({ code: "protocol" });
  }
  const copy = services.writeHTML("x", "");
  reply(lines.length, true);
  await expect(copy).rejects.toMatchObject({ code: "protocol" });
});
