/** SMAppServiceStatus. A pending or revoked consent must be resolved in
 * System Settings. Never re-register in an attempt to override that choice. */
export function loginService(
  status: () => number,
  change: (enabled: boolean) => boolean,
  enabled?: boolean,
): boolean {
  const current = status();
  if (![0, 1, 2].includes(current)) throw new Error("Login service unavailable for this bundle");
  if (enabled === undefined) return current === 1;
  if (enabled && current === 2) throw new Error("Approve the login item in System Settings");
  if (current === Number(enabled)) return enabled;
  if (!change(enabled)) throw new Error("Could not change login item");
  const next = status();
  if (enabled && next === 2) throw new Error("Approve the login item in System Settings");
  if (next !== Number(enabled)) throw new Error("Could not confirm login item preference");
  return enabled;
}

/** Service Management must see the running app's own signed bundle. These
 * synchronous calls do not create UI, launch helpers or open Settings. */
export function macLoginItem(enabled?: boolean): boolean {
  const { dlopen, linkSymbols } = require("bun:ffi") as typeof import("bun:ffi");
  const framework = dlopen(
    "/System/Library/Frameworks/ServiceManagement.framework/ServiceManagement",
    {
      // biome-ignore-start lint/style/useNamingConvention: exact Objective-C runtime symbol names
      class_getMethodImplementation: { args: ["ptr", "ptr"], returns: "ptr" },
      objc_getClass: { args: ["cstring"], returns: "ptr" },
      sel_registerName: { args: ["cstring"], returns: "ptr" },
      objc_msgSend: { args: ["ptr", "ptr"], returns: "ptr" },
      // biome-ignore-end lint/style/useNamingConvention: exact Objective-C runtime symbol names
    },
  );
  try {
    const { class_getMethodImplementation, objc_getClass, sel_registerName, objc_msgSend } =
      framework.symbols;
    const service = objc_getClass(Buffer.from("SMAppService\0"));
    if (!service) throw new Error("Login items require macOS 13 or newer");
    const app = objc_msgSend(service, sel_registerName(Buffer.from("mainAppService\0")));
    if (!app) throw new Error("Expected a signed application bundle");
    // Each selector has its own ABI. status returns NSInteger. The two
    // registration methods accept a nullable NSError** and return BOOL.
    const status = sel_registerName(Buffer.from("status\0"));
    const method = enabled ? "registerAndReturnError" : "unregisterAndReturnError";
    const change = sel_registerName(Buffer.from(`${method}:\0`));
    const statusPtr = class_getMethodImplementation(service, status);
    const changePtr = class_getMethodImplementation(service, change);
    if (!statusPtr || !changePtr) throw new Error("Login service unavailable");
    const messages = linkSymbols({
      status: { ptr: statusPtr, args: ["ptr", "ptr"], returns: "i64" },
      change: { ptr: changePtr, args: ["ptr", "ptr", "ptr"], returns: "i8" },
    });
    try {
      return loginService(
        () => Number(messages.symbols.status(app, status)),
        () => messages.symbols.change(app, change, null) !== 0,
        enabled,
      );
    } finally {
      messages.close();
    }
  } finally {
    framework.close();
  }
}
