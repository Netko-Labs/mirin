/** Formatted clipboard representations in desktop:1. */

import type { DesktopServices } from "../desktop.ts";
import { isPNG, MAX_PNG } from "./desktop-png.ts";
import { type DesktopRequest, invalid, isText } from "./desktop-wire.ts";

export type ClipboardCommand =
  | { op: "readHtml" | "readImage" }
  | { op: "writeHtml"; html: string; text: string }
  | { op: "writeImage"; png: string };

type ClipboardServices = Pick<
  DesktopServices,
  "readHTML" | "writeHTML" | "readImage" | "writeImage"
>;

const MAX_TEXT = 1024 * 1024;

function boundedText(value: unknown): value is string {
  return isText(value) && value.length <= MAX_TEXT && Buffer.byteLength(value) <= MAX_TEXT;
}

export function clipboardServices(request: DesktopRequest): ClipboardServices {
  return {
    readHTML: () =>
      request(
        { op: "readHtml" },
        (value): value is string | null => value === null || (boundedText(value) && value !== ""),
      ),
    async writeHTML(html, text) {
      if (!boundedText(html) || !html || !boundedText(text)) return invalid();
      await request({ op: "writeHtml", html, text }, (value) => value === null);
    },
    async readImage() {
      let image: Uint8Array | null = null;
      await request({ op: "readImage" }, (value): value is string | null => {
        if (value === null) return true;
        if (typeof value !== "string" || value.length > Math.ceil(MAX_PNG / 3) * 4) return false;
        const bytes = Buffer.from(value, "base64");
        if (bytes.toString("base64") !== value || !isPNG(bytes)) return false;
        image = new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.length);
        return true;
      });
      return image;
    },
    async writeImage(png) {
      if (!(png instanceof Uint8Array) || png.byteLength > MAX_PNG) return invalid();
      const bytes = Buffer.from(png);
      if (!isPNG(bytes)) return invalid();
      await request({ op: "writeImage", png: bytes.toString("base64") }, (value) => value === null);
    },
  };
}
