/**
 * An app nothing has read says only where the keyboard is, and its first
 * reader finds all of it (`access/stub.rs`): a list replaced every 250 ms by
 * a longer or shorter one, and a field that takes the keyboard a second in,
 * watched by `unread.py`, which follows the focus as the Dashi shell does
 * and then reads the app.
 * Prints what it heard and exits non-zero when that is not so.
 *
 *   bench/a11y/run.sh on /dev/null bun bench/a11y/unread.tsx <host> --visible
 */

import { useEffect, useState } from "react";
import {
  render,
  spawnNativeHost,
  startHeadlessDisplay,
  Text,
  TextInput,
  View,
} from "../../src/index.ts";

const args = Bun.argv.slice(2);
const [binary] = args.filter((arg) => !arg.startsWith("--"));
if (!binary) {
  console.error("usage: bun bench/a11y/unread.tsx <host> [--visible]");
  process.exit(2);
}
const display = args.includes("--visible") ? null : await startHeadlessDisplay();
const APP = "unread check";
const ROWS = 200;

function App() {
  const [turn, setTurn] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setTurn((now) => now + 1), 250);
    return () => clearInterval(timer);
  }, []);
  return (
    <View style={{ flex: 1, padding: 16, gap: 10, backgroundColor: "#18181b" }}>
      <TextInput value="first" autoFocus accessibilityLabel="First" style={{ color: "#fff" }} />
      {turn >= 4 && (
        <TextInput value="second" autoFocus accessibilityLabel="Second" style={{ color: "#fff" }} />
      )}
      {Array.from({ length: ROWS + (turn % 2) * 50 }, (_, row) => (
        <Text key={`${turn}-${row}`} style={{ color: "#aaa" }}>{`Row ${row} of ${turn}`}</Text>
      ))}
    </View>
  );
}

const watcher = Bun.spawn(["python3", "-I", new URL("./unread.py", import.meta.url).pathname, APP]);
const lines = watcher.stdout.pipeThrough(new TextDecoderStream()).getReader();
await lines.read();
const transport = spawnNativeHost(binary, {
  title: APP,
  appName: APP,
  width: 500,
  height: 400,
  env: { ...display?.env, MIRIN_METAL_ACCESS_CHECK: "1" },
  onStderr(line) {
    if (!line.startsWith("[mirin-metal-host] MIRIN")) console.error(line);
  },
});
const root = render(<App />, transport);
const heard = (await lines.read()).value ?? "";
console.log(heard.trim());
root.unmount();
display?.close();

const found = JSON.parse(heard);
const wrong = [
  Object.keys(found.before).some((signal) => signal !== "StateChanged") &&
    "it told a bus nobody reads about more than the focus",
  found.focused < 1 && "the focus went unheard",
  found.name !== "Second" && "the focused field was not the one read",
  !found.parent && "the focused field has no parent",
  // The app, its window, two fields with a run of text each, the rows.
  found.walked < ROWS + 4 && "the first reader found a part of the tree",
  !found.after.AddAccessible && "a reader stopped hearing of changes",
].filter(Boolean);
for (const line of wrong) console.error(`unread check: ${line}`);
if (wrong.length === 0) console.log("unread check: ok");
process.exit(wrong.length > 0 ? 1 : 0);
