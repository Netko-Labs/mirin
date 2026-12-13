// Run from packages/mirin-metal with bun demo/file-transfers.tsx [host].
import { useState } from "react";
import { type DropInfo, render, spawnNativeHost, Text, View } from "../src/index.ts";

const examples = ["counter.tsx", "inks.tsx"].map((file) =>
  Bun.fileURLToPath(new URL(file, import.meta.url)),
);

function FileTransfers() {
  const [files, setFiles] = useState(examples);
  const [hover, setHover] = useState(false);
  const [status, setStatus] = useState("Drop files below to replace the example selection.");

  function receive(event: DropInfo): void {
    setHover(event.phase === "enter" || event.phase === "over");
    if (event.phase === "drop") {
      setFiles(event.paths);
      setStatus("Selection updated. Drag it to another app to offer a copy.");
    }
  }

  return (
    <View style={{ flex: 1, gap: 18, padding: 24, backgroundColor: "#f3f5fa" }}>
      <Text style={{ fontSize: 22, fontWeight: "600", color: "#1c2740" }}>File transfers</Text>
      <View
        style={{ padding: 22, borderRadius: 12, backgroundColor: hover ? "#d0f2e4" : "#dfe6f6" }}
        onDrop={receive}
      >
        <Text style={{ color: "#223861" }}>{hover ? "Release to select" : "Drop files here"}</Text>
      </View>
      <View
        style={{ gap: 6, padding: 18, borderRadius: 12, backgroundColor: "#233c70" }}
        dragFiles={{ paths: files }}
        onDragEnd={({ dropped }) =>
          setStatus(dropped ? "Copy accepted." : "Cancelled or unavailable.")
        }
      >
        <Text style={{ fontSize: 17, color: "#ffffff" }}>Drag selection ({files.length})</Text>
        {files.slice(0, 3).map((path, index) => (
          <Text key={`${index}-${path}`} style={{ color: "#dee9ff" }}>
            {path.split(/[\\/]/).at(-1)}
          </Text>
        ))}
      </View>
      <Text style={{ color: "#465574" }}>{status}</Text>
    </View>
  );
}

const binary =
  Bun.argv[2] ??
  Bun.fileURLToPath(
    new URL("../../../crates/mirin-metal/target/debug/mirin-metal-host", import.meta.url),
  );
render(
  <FileTransfers />,
  spawnNativeHost(binary, { title: "File transfers", width: 560, height: 410 }),
);
