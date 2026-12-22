/** Launch Services targets the bundle executable (the Bun driver). The
 * window host runs AppKit separately. Receive only open events using the
 * non-UI CoreServices AEMach API, without a second AppKit event loop. */
import { extname } from "node:path";
import { fileURLToPath } from "node:url";
import { encodeLaunch, MAX_BYTES, type Receiver } from "./instance-launch.ts";

declare const MIRIN_COMPILED_APP_ID: string;
declare const MIRIN_COMPILED_SCHEME: string;
declare const MIRIN_COMPILED_DOCUMENTS: boolean;
declare const MIRIN_COMPILED_EXTENSION: string;

interface Associations {
  scheme: string;
  documents: boolean;
  extension: string;
}

function code(tag: string): number {
  return Buffer.from(tag).readUInt32BE();
}

export function openArgument(value: string, file: boolean, options: Associations): string {
  if (/[\p{Cc}]/u.test(value)) throw new Error("Invalid open event");
  if (!file) {
    if (
      !options.scheme ||
      !value.toLowerCase().startsWith(`${options.scheme}:`) ||
      new URL(value).protocol !== `${options.scheme}:`
    )
      throw new Error("Unexpected scheme");
    return value;
  }
  if (!options.documents || !value.startsWith("file:///")) throw new Error("Expected a local file");
  const url = new URL(value);
  const path = fileURLToPath(url);
  if (
    url.search ||
    url.hash ||
    path.includes("\0") ||
    (options.extension && extname(path).toLowerCase() !== `.${options.extension}`)
  )
    throw new Error("Unexpected file");
  return path;
}

function coreServices() {
  const { dlopen } = require("bun:ffi") as typeof import("bun:ffi");
  // On 64-bit macOS OSErr is signed 16-bit, OSStatus is signed 32-bit
  // and both long and Size are signed 64-bit. AEDesc fits in 16 bytes.
  return dlopen("/System/Library/Frameworks/CoreServices.framework/CoreServices", {
    AEGetRegisteredMachPort: { args: [], returns: "u32" },
    mach_msg: { args: ["ptr", "u32", "u32", "u32", "u32", "u32", "u32"], returns: "i32" },
    AEDecodeMessage: { args: ["ptr", "ptr", "ptr"], returns: "i32" },
    AEGetAttributePtr: { args: ["ptr", "u32", "u32", "ptr", "ptr", "i64", "ptr"], returns: "i16" },
    AEGetParamPtr: { args: ["ptr", "u32", "u32", "ptr", "ptr", "i64", "ptr"], returns: "i16" },
    AEGetParamDesc: { args: ["ptr", "u32", "u32", "ptr"], returns: "i16" },
    AECountItems: { args: ["ptr", "ptr"], returns: "i16" },
    AEGetNthPtr: { args: ["ptr", "i64", "u32", "ptr", "ptr", "ptr", "i64", "ptr"], returns: "i16" },
    AEPutParamPtr: { args: ["ptr", "u32", "u32", "ptr", "i64"], returns: "i16" },
    AESendMessage: { args: ["ptr", "ptr", "i32", "i64"], returns: "i32" },
    AEDisposeDesc: { args: ["ptr"], returns: "i16" },
  });
}

type AppleEvents = ReturnType<typeof coreServices>["symbols"];

function argumentsOf(api: AppleEvents, event: Buffer, options: Associations): string[] {
  const attribute = (key: string, type = "type"): number => {
    const result = Buffer.alloc(4);
    if (api.AEGetAttributePtr(event, code(key), code(type), null, result, 4n, null))
      throw new Error("Missing event attribute");
    return result.readUInt32LE();
  };
  if (attribute("seid", "long") !== process.geteuid?.()) throw new Error("Unexpected sender");
  const group = attribute("evcl");
  const id = attribute("evid");
  const output = Buffer.alloc(MAX_BYTES);
  const size = new BigInt64Array(1);
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let remaining = MAX_BYTES;
  function argument(status: number, file: boolean): string {
    const length = Number(size[0]);
    if (status || !(length > 0 && length <= remaining)) throw new Error("Invalid open argument");
    remaining -= length;
    return openArgument(decoder.decode(output.subarray(0, length)), file, options);
  }
  const direct = code("----");
  if (group === code("GURL") && id === code("GURL")) {
    const result = api.AEGetParamPtr(
      event,
      direct,
      code("utf8"),
      null,
      output,
      BigInt(remaining),
      size,
    );
    return [argument(result, false)];
  }
  if (group !== code("aevt")) throw new Error("Unexpected event class");
  if (id === code("oapp")) return [];
  const list = Buffer.alloc(16);
  if (
    id !== code("odoc") ||
    !options.documents ||
    api.AEGetParamDesc(event, direct, code("list"), list)
  )
    throw new Error("Unexpected application event");
  try {
    const count = new BigInt64Array(1);
    if (api.AECountItems(list, count) || !count[0] || count[0] < 1 || count[0] > 256)
      throw new Error("Invalid document count");
    return Array.from({ length: Number(count[0]) }, (_, index) => {
      const result = api.AEGetNthPtr(
        list,
        BigInt(index + 1),
        code("furl"),
        null,
        null,
        output,
        BigInt(remaining),
        size,
      );
      return argument(result, true);
    });
  } finally {
    api.AEDisposeDesc(list);
  }
}

function receiveOne(api: AppleEvents, message: Buffer, options: Associations): string[] {
  const event = Buffer.alloc(16);
  const reply = Buffer.alloc(16);
  if (api.AEDecodeMessage(message, event, reply)) return [];
  try {
    const args = argumentsOf(api, event, options);
    encodeLaunch(args, process.cwd(), false);
    return args;
  } catch {
    // errAEEventNotHandled. Never include rejected paths or URLs in diagnostics.
    api.AEPutParamPtr(reply, code("errn"), code("long"), new Int32Array([-1708]), 4n);
    return [];
  } finally {
    if (reply.readUInt32LE() === code("aevt")) api.AESendMessage(reply, null, 0x1011, 0n);
    api.AEDisposeDesc(reply);
    api.AEDisposeDesc(event);
  }
}

export function listenForOpenEvents(options: Associations, receive: Receiver): () => void {
  const library = coreServices();
  const api = library.symbols;
  const port = api.AEGetRegisteredMachPort();
  if (!port) {
    library.close();
    throw new Error("Could not receive macOS open events");
  }
  // Receive one bounded message per tick, never block the driver. Request
  // an audit trailer for the sender identity. The system owns the port.
  const message = Buffer.alloc(MAX_BYTES + 4096);
  const timer = setInterval(() => {
    if (api.mach_msg(message, 0x03000102, 0, message.length, port, 0, 0)) return;
    const args = receiveOne(api, message, options);
    if (args.length) {
      Promise.resolve()
        .then(() => receive({ args, cwd: process.cwd() }))
        .catch(() => {
          console.error("Application declined macOS open event");
        });
    }
  }, 100);
  timer.unref();
  return () => {
    clearInterval(timer);
    library.close();
  };
}

export function packagedOpenEvents(appId: string, receive: Receiver): (() => void) | undefined {
  if (
    process.platform !== "darwin" ||
    typeof MIRIN_COMPILED_APP_ID !== "string" ||
    MIRIN_COMPILED_APP_ID !== appId ||
    typeof MIRIN_COMPILED_SCHEME !== "string" ||
    (!MIRIN_COMPILED_SCHEME && !MIRIN_COMPILED_DOCUMENTS)
  )
    return;
  return listenForOpenEvents(
    {
      scheme: MIRIN_COMPILED_SCHEME,
      documents: MIRIN_COMPILED_DOCUMENTS,
      extension: MIRIN_COMPILED_EXTENSION,
    },
    receive,
  );
}
