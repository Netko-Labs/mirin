/**
 * `make` run where React finds no `console.timeStamp`, which is how its
 * development build decides, once, whether to record every component's render
 * as a `performance.measure` for a browser's profiler. Bun keeps each entry
 * for the life of the process and has no such profiler: an app that renders
 * 60 times a second grew by 190 MB/s. An app's own measures are left alone.
 */
export function withoutUserTiming<Made>(make: () => Made): Made {
  const own = Object.getOwnPropertyDescriptor(console, "timeStamp");
  Object.defineProperty(console, "timeStamp", { value: undefined, configurable: true });
  try {
    return make();
  } finally {
    if (own) Object.defineProperty(console, "timeStamp", own);
    else Reflect.deleteProperty(console, "timeStamp");
  }
}
