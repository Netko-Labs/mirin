/** Each window share belongs to the host that presented the system picker. */
import { DesktopError, type DesktopServices, type WindowShare } from "../desktop.ts";
import { isPNG, MAX_PNG } from "./desktop-png.ts";
import type { DesktopRequest } from "./desktop-wire.ts";

export type SharingCommand =
  | { op: "shareWindow" }
  | { op: "shareFrame" | "stopSharing"; session: number };

function isSession(value: unknown): value is string | null {
  return (
    value === null ||
    (typeof value === "string" &&
      /^[1-9][0-9]{0,15}$/.test(value) &&
      Number.isSafeInteger(Number(value)))
  );
}

function windowShare(request: DesktopRequest, session: number): WindowShare {
  let stopped = false;
  let reading = false;
  let stopping: Promise<void> | undefined;
  return {
    async frame() {
      if (stopped || reading) throw new DesktopError("unavailable");
      reading = true;
      try {
        const encoded = await request(
          { op: "shareFrame", session },
          (data): data is string =>
            typeof data === "string" && data.length <= Math.ceil(MAX_PNG / 3) * 4,
        );
        if (stopped) throw new DesktopError("unavailable");
        const bytes = Buffer.from(encoded, "base64");
        if (
          bytes.toString("base64") !== encoded ||
          !isPNG(bytes) ||
          bytes.readUInt32BE(16) > 1280 ||
          bytes.readUInt32BE(20) > 1280
        )
          throw new DesktopError("protocol");
        return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.length);
      } finally {
        reading = false;
      }
    },
    stop() {
      stopped = true;
      stopping ??= request({ op: "stopSharing", session }, (data) => data === null)
        .then(() => {})
        .catch((error: unknown) => {
          stopping = undefined;
          throw error;
        });
      return stopping;
    },
  };
}

export function sharingServices(request: DesktopRequest): Pick<DesktopServices, "shareWindow"> {
  return {
    async shareWindow() {
      let session = 0;
      const token = await request({ op: "shareWindow" }, isSession, (id) => {
        session = id;
      });
      if (token === null) return null;
      if (token !== String(session)) throw new DesktopError("protocol");
      return windowShare(request, session);
    },
  };
}
