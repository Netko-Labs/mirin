import { codeToHtml } from "shiki";

const counter = `import { useState } from "react";
import { render, spawnNativeHost, Text, View } from "@mirinjs/metal";

function Counter() {
  const [count, setCount] = useState(0);

  return (
    <View style={{
      flex: 1, gap: 16, alignItems: "center",
      justifyContent: "center", backgroundColor: "#101114",
    }}>
      <Text style={{ fontSize: 26, color: "#f7f8fc" }}>
        Count: {count}
      </Text>
      <View
        focusable
        onPress={() => setCount(count + 1)}
        style={{
          padding: 12, borderRadius: 8, backgroundColor: "#60e4ff",
        }}
      >
        <Text style={{ color: "#000000" }}>Add one</Text>
      </View>
    </View>
  );
}

const host = "../../crates/mirin-metal/target/debug/mirin-metal-host";
render(<Counter />, spawnNativeHost(host, { title: "Counter" }));`;

const html = await codeToHtml(counter, { lang: "tsx", theme: "github-dark", rootStyle: false });
await Bun.write(
  "src/generated/samples.ts",
  `export const counter = ${JSON.stringify(counter)};\nexport const counterHtml = ${JSON.stringify(html)};\n`,
);
