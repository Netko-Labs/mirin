import { userInfo } from "node:os";
import { profileDriver } from "./update-windows-files.ts";

/** Compare the entire UTF-16 REG_SZ, including its terminator. Never adopt an
 * entry from another install, even with the same id or extra arguments. */
export function loginEntry(
  executable: string,
  existing: Buffer | null,
  change: (value: Buffer | null) => void,
  enabled?: boolean,
): boolean {
  if (executable.length + 2 >= 260 || /["\p{Cc}]/u.test(executable))
    throw new Error("Invalid login executable");
  const expected = wide(`"${executable}"`);
  if (existing && !existing.equals(expected))
    throw new Error("An unrelated login item already exists");
  if (enabled === undefined || enabled === Boolean(existing)) return Boolean(existing);
  change(enabled ? expected : null);
  return enabled;
}

function wide(text: string): Buffer {
  return Buffer.from(`${text}\0`, "utf16le");
}

/** A per-user Startup Apps entry. Leave Windows' separate approval policy
 * alone, even when the user disabled startup from Task Manager. */
export function windowsLoginItem(id: string, enabled?: boolean): boolean {
  const app = process.execPath;
  if (!profileDriver(app, userInfo().homedir))
    throw new Error("Install the application under your local Windows profile");
  const { dlopen } = require("bun:ffi") as typeof import("bun:ffi");
  // HKEY is pointer-sized on the 64-bit Windows builds supported by Bun.
  const library = dlopen("advapi32.dll", {
    RegOpenCurrentUser: { args: ["u32", "ptr"], returns: "i32" },
    RegGetValueW: { args: ["u64", "ptr", "ptr", "u32", "ptr", "ptr", "ptr"], returns: "i32" },
    RegSetKeyValueW: { args: ["u64", "ptr", "ptr", "u32", "ptr", "u32"], returns: "i32" },
    RegDeleteKeyValueW: { args: ["u64", "ptr", "ptr"], returns: "i32" },
    RegCloseKey: { args: ["u64"], returns: "i32" },
  });
  const registry = library.symbols;
  const key = new BigUint64Array(1);
  try {
    const access = enabled === undefined ? 1 : 3; // KEY_QUERY_VALUE, plus KEY_SET_VALUE on change
    if (registry.RegOpenCurrentUser(access, key) !== 0)
      throw new Error("Cannot open user registry");
    const [user] = key;
    if (!user) throw new Error("Expected a current user registry key");
    const path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const name = wide(id);
    const data = Buffer.alloc(260 * 2);
    const size = new Uint32Array([data.length]);
    const result = registry.RegGetValueW(user, path, name, 2, null, data, size); // RRF_RT_REG_SZ
    if (result !== 0 && result !== 2) throw new Error("Could not read login item");
    const existing = result === 2 ? null : data.subarray(0, size[0]);
    return loginEntry(
      app,
      existing,
      (value) => {
        const code = value
          ? registry.RegSetKeyValueW(user, path, name, 1, value, value.length)
          : registry.RegDeleteKeyValueW(user, path, name);
        if (code !== 0) throw new Error("Could not change login item");
      },
      enabled,
    );
  } finally {
    if (key[0]) registry.RegCloseKey(key[0]);
    library.close();
  }
}
