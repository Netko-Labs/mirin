/** Exchange two complete directories without an interval where the launcher
 * is absent. The same operation undoes a failed restart. */
interface Exchange {
  swap(): void;
  close(): void;
}

export async function directoryExchange(left: string, right: string): Promise<Exchange> {
  const { dlopen } = await import("bun:ffi");
  if (
    !left.startsWith("/") ||
    !right.startsWith("/") ||
    left.includes("\0") ||
    right.includes("\0")
  )
    throw new Error("Expected absolute application paths");
  const a = Buffer.from(`${left}\0`);
  const b = Buffer.from(`${right}\0`);
  const check = (result: number): void => {
    if (result !== 0) throw new Error("Could not exchange the application directories");
  };
  if (process.platform === "darwin") {
    const libc = dlopen("/usr/lib/libSystem.B.dylib", {
      renamex_np: { args: ["cstring", "cstring", "u32"], returns: "i32" },
    });
    // sys/stdio.h, RENAME_SWAP.
    return { swap: () => check(libc.symbols.renamex_np(a, b, 2)), close: () => libc.close() };
  }
  if (process.platform === "linux") {
    const libc = dlopen("libc.so.6", {
      renameat2: { args: ["i32", "cstring", "i32", "cstring", "u32"], returns: "i32" },
    });
    // AT_FDCWD, RENAME_EXCHANGE. Both buffers are absolute and NUL terminated.
    return {
      swap: () => check(libc.symbols.renameat2(-100, a, -100, b, 2)),
      close: () => libc.close(),
    };
  }
  throw new Error("This system cannot exchange application directories");
}
