function report(error: unknown): void {
  console.error("[mirin-metal] a transport listener threw:", error);
}

// A listener runs inside the stdio reader. Keep the reader alive when app
// code throws or an async activation handler rejects a desktop request.
export function tell<T>(all: Iterable<(value: T) => void>, value: T): void {
  for (const listener of all) {
    try {
      const result: unknown = listener(value);
      if (result instanceof Promise) void result.catch(report);
    } catch (error) {
      report(error);
    }
  }
}
