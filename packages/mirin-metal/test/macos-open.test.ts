import { expect, test } from "bun:test";
import { listenForOpenEvents, openArgument } from "../src/lib/macos-open.ts";

const options = { scheme: "mirin-notes", documents: true, extension: "txt" };

test.skipIf(process.platform === "win32")(
  "Apple Event arguments must match the declared scheme or file type",
  () => {
    expect(openArgument("mirin-notes://open/note", false, options)).toBe("mirin-notes://open/note");
    expect(openArgument("file:///tmp/A%20draft.TXT", true, options)).toBe("/tmp/A draft.TXT");
    for (const url of [
      "other:abc",
      "file:///etc/passwd",
      "mirin-notes:\ncommand",
      "mirin-notes://[",
    ])
      expect(() => openArgument(url, false, options)).toThrow();
    for (const file of [
      "file://server/pass.txt",
      "file:///tmp/%00.txt",
      "file:///tmp/other.exe",
      "file:///tmp/a.txt?a",
      "/tmp/a.txt",
    ])
      expect(() => openArgument(file, true, options)).toThrow();
    expect(() =>
      openArgument("file:///tmp/a.txt", true, { ...options, documents: false }),
    ).toThrow();
  },
);

// Address only our own Mach port. This never asks Launch Services to
// register a bundle, change file defaults or open a document.
test.skipIf(process.platform !== "darwin")(
  "URL and file events reach the same local receiver",
  async () => {
    const { dlopen } = await import("bun:ffi");
    const library = dlopen("/System/Library/Frameworks/CoreServices.framework/CoreServices", {
      AEGetRegisteredMachPort: { args: [], returns: "u32" },
      AECreateDesc: { args: ["u32", "ptr", "i64", "ptr"], returns: "i16" },
      AECreateAppleEvent: { args: ["u32", "u32", "ptr", "i16", "i32", "ptr"], returns: "i16" },
      AEPutParamPtr: { args: ["ptr", "u32", "u32", "ptr", "i64"], returns: "i16" },
      AECreateList: { args: ["ptr", "i64", "u8", "ptr"], returns: "i16" },
      AEPutPtr: { args: ["ptr", "i64", "u32", "ptr", "i64"], returns: "i16" },
      AEPutParamDesc: { args: ["ptr", "u32", "ptr"], returns: "i16" },
      AESendMessage: { args: ["ptr", "ptr", "i32", "i64"], returns: "i32" },
      AEDisposeDesc: { args: ["ptr"], returns: "i16" },
    });
    const ae = library.symbols;
    const tag = (text: string): number => Buffer.from(text).readUInt32BE();
    const launches: string[][] = [];
    const stop = listenForOpenEvents(options, ({ args }) => {
      launches.push(args);
    });
    const target = Buffer.alloc(16);
    try {
      const port = new Uint32Array([ae.AEGetRegisteredMachPort()]);
      expect(ae.AECreateDesc(tag("port"), port, 4n, target)).toBe(0);
      for (const value of [
        "other-scheme:rejected",
        "mirin-notes://note/1",
        "file:///tmp/a%20file.txt",
      ]) {
        const data = Buffer.from(value);
        const event = Buffer.alloc(16);
        const document = value.startsWith("file:");
        expect(
          ae.AECreateAppleEvent(
            tag(document ? "aevt" : "GURL"),
            tag(document ? "odoc" : "GURL"),
            target,
            -1,
            0,
            event,
          ),
        ).toBe(0);
        try {
          if (document) {
            const list = Buffer.alloc(16);
            expect(ae.AECreateList(null, 0n, 0, list)).toBe(0);
            try {
              expect(ae.AEPutPtr(list, 0n, tag("furl"), data, BigInt(data.length))).toBe(0);
              expect(ae.AEPutParamDesc(event, tag("----"), list)).toBe(0);
            } finally {
              ae.AEDisposeDesc(list);
            }
          } else {
            expect(
              ae.AEPutParamPtr(event, tag("----"), tag("utf8"), data, BigInt(data.length)),
            ).toBe(0);
          }
          expect(ae.AESendMessage(event, null, 0x1011, 0n)).toBe(0);
        } finally {
          ae.AEDisposeDesc(event);
        }
      }
      const until = performance.now() + 2500;
      while (launches.length < 2 && performance.now() < until) await Bun.sleep(20);
      expect(launches).toEqual([["mirin-notes://note/1"], ["/tmp/a file.txt"]]);
    } finally {
      stop();
      ae.AEDisposeDesc(target);
      library.close();
    }
  },
);
