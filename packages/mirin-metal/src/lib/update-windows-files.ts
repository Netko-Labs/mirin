/** Narrow filesystem operations for a compiled Windows application update. */
import { userInfo } from "node:os";
import { win32 } from "node:path";

const ATTR_DIRECTORY = 0x10;
const ATTR_REPARSE = 0x400;
const DRIVE_FIXED = 3;

// GetFileAttributesW and MoveFileW use NUL-terminated UTF-16. Do not allow
// device paths, alternate streams, NT aliases, or normalized dot components.
function localPath(path: string): boolean {
  return (
    path.length < 260 &&
    /^[a-z]:\\/i.test(path) &&
    path
      .slice(3)
      .split("\\")
      .every(
        (part) =>
          part.length > 0 &&
          !/[\p{Cc}/:*?"<>|]|[ .]$/u.test(part) &&
          !/^(con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)/i.test(part),
      )
  );
}

export function profileDriver(app: string, home: string): boolean {
  return (
    localPath(home) &&
    localPath(app) &&
    app.toLowerCase().startsWith(`${home.toLowerCase()}\\`) &&
    win32.basename(app) === "app.exe"
  );
}

export interface WindowsFiles {
  check(path: string, directory: boolean): void;
  move(source: string, destination: string): void;
}

interface NativeFiles extends WindowsFiles {
  close(): void;
}

function wide(value: string): Buffer {
  return Buffer.from(`${value}\0`, "utf16le");
}

export async function openWindowsFiles(app: string): Promise<NativeFiles> {
  if (process.platform !== "win32" || !profileDriver(app, userInfo().homedir))
    throw new Error("Install the app under your local Windows user profile");
  const { dlopen } = await import("bun:ffi");
  // Only call fixed kernel32 functions. Buffer arguments stay live for the
  // synchronous call. GetModuleFileNameW's count is in UTF-16 code units.
  const lib = dlopen("kernel32.dll", {
    GetModuleFileNameW: { args: ["ptr", "ptr", "u32"], returns: "u32" },
    GetDriveTypeW: { args: ["ptr"], returns: "u32" },
    GetFileAttributesW: { args: ["ptr"], returns: "u32" },
    MoveFileW: { args: ["ptr", "ptr"], returns: "i32" },
  });
  const api = lib.symbols;
  try {
    const image = Buffer.alloc(260 * 2);
    const length = api.GetModuleFileNameW(null, image, image.length / 2);
    if (
      !length ||
      length >= image.length / 2 ||
      image.toString("utf16le", 0, 2 * length).toLowerCase() !== app.toLowerCase() ||
      api.GetDriveTypeW(wide(app.slice(0, 3))) !== DRIVE_FIXED
    )
      throw new Error("Expected the running app on a local disk");
    return {
      check(path, directory) {
        if (!localPath(path)) throw new Error("Expected a local update path");
        let part = path.slice(0, 2);
        for (const component of path.slice(3).split("\\")) {
          part += `\\${component}`;
          const flags = api.GetFileAttributesW(wide(part));
          if (
            flags === 0xffffffff ||
            flags & ATTR_REPARSE ||
            Boolean(flags & ATTR_DIRECTORY) !== (part !== path || directory)
          )
            throw new Error("Update paths cannot include reparse points or unexpected files");
        }
      },
      move(source, destination) {
        // MoveFileW refuses to replace an occupied destination. Both names
        // are fixed siblings or in the reserved staging directory.
        if (
          !localPath(source) ||
          !localPath(destination) ||
          !api.MoveFileW(wide(source), wide(destination))
        )
          throw new Error("Could not move the Windows driver");
      },
      close: () => lib.close(),
    };
  } catch (error) {
    lib.close();
    throw error;
  }
}
