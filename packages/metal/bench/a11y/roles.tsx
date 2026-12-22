/**
 * What a screen reader reads of the roles, states, values and relations
 * `access/roles.rs` and `access/relations.rs` publish, read over AT-SPI by
 * `roles.py` (Atspi, as Orca does), and whether its steps of a slider reach
 * the app (`onAccessibilityAction`), as a disclosure's `expand` reaches its
 * press. Prints the read and exits non-zero
 * when something expected is missing.
 *
 *   bench/a11y/run.sh on /dev/null bun bench/a11y/roles.tsx <host> --visible
 *
 * (in a nested compositor: `dashi-comp --backend winit --no-xwayland -c …`).
 */

import { useState } from "react";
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
  console.error("usage: bun bench/a11y/roles.tsx <host> [--visible]");
  process.exit(2);
}
const display = args.includes("--visible") ? null : await startHeadlessDisplay();
const APP = "roles check";
const steps: string[] = [];

function App() {
  const [volume, setVolume] = useState(4);
  return (
    <View style={{ flex: 1, padding: 16, gap: 10, backgroundColor: "#18181b" }}>
      <View
        accessibilityRole="dialog"
        accessibilityLabelledBy="title"
        accessibilityDescribedBy={["body"]}
        style={{ gap: 6 }}
      >
        <Text nativeID="title" style={{ color: "#fff" }}>
          Delete the file?
        </Text>
        <View nativeID="body">
          <Text style={{ color: "#aaa" }}>It can't be undone.</Text>
        </View>
        <View
          accessibilityRole="checkbox"
          accessibilityLabel="All files"
          accessibilityState={{ checked: "mixed" }}
          onPress={() => {}}
          style={{ height: 16, width: 16, backgroundColor: "#444" }}
        />
        <View
          accessibilityRole="button"
          accessibilityLabel="Bold"
          accessibilityState={{ pressed: true }}
          onPress={() => {}}
          style={{ height: 16, width: 16, backgroundColor: "#444" }}
        />
        <TextInput
          value="x@"
          accessibilityLabel="Mail"
          accessibilityState={{ invalid: true, required: true }}
          style={{ width: 120, color: "#fff" }}
        />
      </View>
      <View accessibilityRole="tablist" style={{ flexDirection: "row" }}>
        <View
          accessibilityRole="tab"
          accessibilityLabel="General"
          accessibilityControls="panel"
          onPress={() => {}}
          style={{ width: 60, height: 20, backgroundColor: "#333" }}
        />
      </View>
      <View nativeID="panel" accessibilityRole="tabpanel" accessibilityLabel="General settings" />
      <View accessibilityRole="separator" style={{ height: 1, backgroundColor: "#333" }} />
      <View
        accessibilityLabel="More"
        accessibilityState={{ expanded: false }}
        onPress={() => steps.push("expand")}
        style={{ width: 40, height: 16, backgroundColor: "#333" }}
      />
      <View
        focusable
        accessibilityRole="slider"
        accessibilityLabel="Volume"
        accessibilityValue={{ min: 0, max: 10, now: volume }}
        onAccessibilityAction={(event) => {
          steps.push(event.action);
          setVolume((now) => now + (event.action === "increment" ? 1 : -1));
        }}
        style={{ width: 120, height: 12, backgroundColor: "#52525b" }}
      />
      <View
        accessibilityRole="progressbar"
        accessibilityLabel="Copying"
        accessibilityValue={{ min: 0, max: 100, now: 25 }}
      />
    </View>
  );
}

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
await Bun.sleep(2500);
const probe = new URL("./roles.py", import.meta.url).pathname;
const read = Bun.spawnSync(["python3", "-I", probe, APP]);
const out = read.stdout.toString() + read.stderr.toString();
console.log(out);
await Bun.sleep(500);

const expected = [
  "dialog 'Delete the file?' desc=\"It can't be undone.\"",
  "check box 'All files' [indeterminate]",
  "toggle button 'Bold' [pressed]",
  "'Mail' [editable,invalid-entry,required]",
  "controller-for=['General settings']",
  "separator",
  "slider 'Volume'",
  "value=4.0 in 0.0..10.0",
  "actions=increment,decrement",
  "progress bar 'Copying'",
  "value=25.0 in 0.0..100.0",
];
const missing = expected.filter((part) => !out.includes(part));
const heard = [...steps].sort().join(",");
console.log(`the app heard: ${heard}`);
root.unmount();
display?.close();
if (missing.length > 0 || heard !== "decrement,expand,increment") {
  for (const part of missing) console.error(`roles check: missing ${part}`);
  process.exit(1);
}
console.log("roles check: ok");
process.exit(0);
