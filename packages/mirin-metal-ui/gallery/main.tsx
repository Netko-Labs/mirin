/**
 * The gallery: every metal-ui part, styled both ways side by side (style
 * objects on the left, Tailwind on the right), with toasts.
 *
 *   cargo build --manifest-path crates/mirin-metal/Cargo.toml --locked --release --bin mirin-metal-host
 *   cd packages/mirin-metal-ui && bun gallery/main.tsx [host] [--dark]
 */

import { join } from "node:path";
import { render, ScrollView, spawnNativeHost, Text, View } from "@mirinjs/metal";
import type { ReactElement } from "react";
import { LayerHost } from "../src/behaviors/layer-host.tsx";
import { Toast } from "../src/parts/index.ts";
import { ThemeProvider, useTheme } from "../src/styling/theme.ts";
import { TailwindStyles } from "../src/tailwind/index.tsx";
import { ClassesGallery } from "./classes.tsx";
import { StyledGallery } from "./styled.tsx";

function Toasts(): ReactElement {
  const t = useTheme();
  return (
    <Toast.Region position="bottom-right">
      {(each) => (
        <Toast.Root
          key={each.id}
          toast={each}
          style={{
            minWidth: 220,
            padding: 12,
            borderRadius: t.radius.lg,
            borderWidth: 1,
            borderColor: t.color.border,
            backgroundColor: t.color.popover,
            shadow: "lg",
          }}
        >
          <Toast.Title>
            <Text style={{ fontSize: t.font.size.sm, color: t.color.foreground }}>
              {each.title}
            </Text>
          </Toast.Title>
        </Toast.Root>
      )}
    </Toast.Region>
  );
}

function Page(): ReactElement {
  const t = useTheme();
  return (
    <ScrollView style={{ flex: 1, backgroundColor: t.color.background }}>
      <View style={{ flexDirection: "row", alignItems: "flex-start" }}>
        <View style={{ flex: 1, minWidth: 0 }}>
          <StyledGallery />
        </View>
        <View style={{ flex: 1, minWidth: 0 }}>
          <ClassesGallery />
        </View>
      </View>
    </ScrollView>
  );
}

export function Gallery({ mode = "light" }: { mode?: "light" | "dark" }): ReactElement {
  return (
    <ThemeProvider mode={mode}>
      <LayerHost>
        <TailwindStyles>
          <Page />
          <Toasts />
        </TailwindStyles>
      </LayerHost>
    </ThemeProvider>
  );
}

if (import.meta.main) {
  const args = Bun.argv.slice(2);
  const host =
    args.find((arg) => !arg.startsWith("--")) ??
    join(import.meta.dir, "../../../crates/mirin-metal/target/release/mirin-metal-host");
  render(
    <Gallery mode={args.includes("--dark") ? "dark" : "light"} />,
    spawnNativeHost(host, { title: "metal-ui gallery" }),
  );
}
