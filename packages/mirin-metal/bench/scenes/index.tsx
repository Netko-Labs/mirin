/**
 * `scenes`: the corpus the engine's gates and benches drive, built from
 * `@mirinjs/metal` alone (no UI kit). A dozen dense screens (text, flex,
 * CSS grid, absolute boxes, overlays through a portal, nested scroll views
 * and long lists, borders, radii and shadows, images and SVG, hover
 * backgrounds), browsed the way the example browser it replaces was: a
 * sidebar of entries (each scene, and variants of it with other words) that
 * filters as you type, the scene beside it, a theme toggle, and a
 * breakpoint at 1000 px where the shell and every scene take a narrower
 * layout. About 900 nodes on screen.
 *
 *   bun bench/scenes/index.tsx [host-binary] [entry]
 *
 * A check settles until `imagesIn()` (`images.tsx`) before it compares what
 * was drawn. Test ids the checks use: `scene:<entry>` (a sidebar entry), `scene-list`
 * (the sidebar's scroll view), `search`, `toggle-theme`, and the scenes' own
 * (`overlay-menu`, `overlay-dialog`, `table-filter`, …).
 */

import { existsSync } from "node:fs";
import { join } from "node:path";
import { type ComponentType, useState } from "react";
import { render, ScrollView, spawnNativeHost, Text, TextInput, View } from "../../src/index.ts";
import { Calendar } from "./calendar.tsx";
import { Cards } from "./cards.tsx";
import { Chat } from "./chat.tsx";
import { Dashboard } from "./dashboard.tsx";
import { Files } from "./files.tsx";
import { Gallery } from "./gallery.tsx";
import { Preload } from "./images.tsx";
import { Inbox } from "./inbox.tsx";
import { Kanban } from "./kanban.tsx";
import { Overlays } from "./overlays.tsx";
import { Icon } from "./parts.tsx";
import { Settings } from "./settings.tsx";
import { Table } from "./table.tsx";
import { BREAKPOINT, DARK, LIGHT, ShellContext, useShell } from "./theme.ts";
import { Typography } from "./typography.tsx";

interface Scene {
  name: string;
  group: string;
  Component: ComponentType<{ seed: number }>;
  /** Fills the pane itself (its own scroll views); otherwise it is shown in one that scrolls. */
  fills?: boolean;
}

const SCENES: Scene[] = [
  { name: "typography", group: "content", Component: Typography },
  { name: "cards", group: "content", Component: Cards },
  { name: "gallery", group: "content", Component: Gallery },
  { name: "dashboard", group: "data", Component: Dashboard },
  { name: "table", group: "data", Component: Table },
  { name: "calendar", group: "data", Component: Calendar },
  { name: "inbox", group: "apps", Component: Inbox, fills: true },
  { name: "chat", group: "apps", Component: Chat, fills: true },
  { name: "files", group: "apps", Component: Files, fills: true },
  { name: "kanban", group: "apps", Component: Kanban, fills: true },
  { name: "settings", group: "forms", Component: Settings },
  { name: "overlays", group: "forms", Component: Overlays },
];

/** Variants of each scene: the same screen with other words (another seed). */
const VARIANTS = 7;

/** Every entry: `<scene>`, then `<scene>-2` … `<scene>-7`. */
const ENTRIES = SCENES.flatMap((scene) =>
  Array.from({ length: VARIANTS }, (_, variant) => ({
    name: variant === 0 ? scene.name : `${scene.name}-${variant + 1}`,
    scene,
    seed: SCENES.indexOf(scene) * 10 + variant + 1,
  })),
);

export function listScenes(): string[] {
  return ENTRIES.map((entry) => entry.name);
}

function Sidebar({
  query,
  setQuery,
  selected,
  select,
}: {
  query: string;
  setQuery: (query: string) => void;
  selected: string;
  select: (name: string) => void;
}) {
  const { theme, wide } = useShell();
  const visible = ENTRIES.filter((entry) => entry.name.includes(query.trim().toLowerCase()));
  return (
    <View
      style={{
        width: wide ? 260 : 200,
        flexShrink: 0,
        backgroundColor: theme.panel,
        borderRightWidth: 1,
        borderColor: theme.border,
      }}
    >
      <View style={{ padding: 12, gap: 10, borderBottomWidth: 1, borderColor: theme.border }}>
        <View
          style={{ flexDirection: "row", alignItems: "baseline", justifyContent: "space-between" }}
        >
          <Text style={{ fontSize: 14, fontWeight: "600", color: theme.text }}>scenes</Text>
          {wide ? (
            <Text style={{ fontSize: 11, color: theme.muted }}>{`${ENTRIES.length} entries`}</Text>
          ) : null}
        </View>
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 6,
            paddingHorizontal: 8,
            borderRadius: 6,
            borderWidth: 1,
            borderColor: theme.border,
            backgroundColor: theme.bg,
          }}
        >
          <Icon name="search" size={14} />
          <TextInput
            testID="search"
            value={query}
            onChangeText={setQuery}
            placeholder="Search scenes…"
            style={{
              flex: 1,
              height: 28,
              fontSize: 13,
              color: theme.text,
              placeholderColor: theme.faint,
            }}
          />
        </View>
      </View>
      <ScrollView testID="scene-list" style={{ flex: 1 }}>
        <View style={{ padding: 6, gap: 1 }}>
          {visible.map((entry, index) => {
            const startsGroup =
              index === 0 || visible[index - 1]?.scene.group !== entry.scene.group;
            const isSelected = entry.name === selected;
            return (
              <View key={entry.name}>
                {startsGroup ? (
                  <View style={{ paddingHorizontal: 8, paddingTop: 10, paddingBottom: 4 }}>
                    <Text style={{ fontSize: 11, fontWeight: "600", color: theme.muted }}>
                      {entry.scene.group.toUpperCase()}
                    </Text>
                  </View>
                ) : null}
                <View
                  testID={`scene:${entry.name}`}
                  onPress={() => select(entry.name)}
                  style={{
                    flexDirection: "row",
                    alignItems: "center",
                    paddingHorizontal: 8,
                    paddingVertical: 5,
                    borderRadius: 6,
                    backgroundColor: isSelected ? theme.hover : undefined,
                    hoverBackgroundColor: theme.hover,
                  }}
                >
                  <Text
                    style={{
                      fontSize: 13,
                      color: theme.text,
                      fontWeight: isSelected ? "600" : "400",
                    }}
                  >
                    {entry.name}
                  </Text>
                </View>
              </View>
            );
          })}
        </View>
      </ScrollView>
      {/* Every image file, decoded before any scene shows one (`images.tsx`). */}
      <View style={{ borderTopWidth: 1, borderColor: theme.border }}>
        <Preload />
      </View>
    </View>
  );
}

export function Scenes({ initial }: { initial?: string }) {
  const [width, setWidth] = useState(1280);
  const [dark, setDark] = useState(true);
  const [query, setQuery] = useState("");
  const [layer, setLayer] = useState<unknown>(null);
  const [selected, setSelected] = useState(
    ENTRIES.some((entry) => entry.name === initial) ? (initial as string) : "typography",
  );
  const theme = dark ? DARK : LIGHT;
  const wide = width >= BREAKPOINT;
  const entry = ENTRIES.find((each) => each.name === selected) ?? ENTRIES[0];
  const { Component, fills } = entry?.scene ?? { Component: Typography, fills: false };
  return (
    <ShellContext.Provider value={{ theme, dark, wide, layer }}>
      {/* The window's own view: its `onLayout` is the window's size. */}
      <View
        onLayout={(bounds) => setWidth(bounds.width)}
        style={{ flex: 1, flexDirection: "row", position: "relative", backgroundColor: theme.bg }}
      >
        <Sidebar query={query} setQuery={setQuery} selected={selected} select={setSelected} />
        <View style={{ flex: 1, minWidth: 0 }}>
          <View
            style={{
              height: 48,
              flexDirection: "row",
              alignItems: "center",
              gap: 10,
              paddingHorizontal: 16,
              borderBottomWidth: 1,
              borderColor: theme.border,
            }}
          >
            <View style={{ flex: 1, minWidth: 0 }}>
              <Text
                numberOfLines={1}
                style={{ fontSize: 13, fontFamily: "monospace", color: theme.text }}
              >
                {`${entry?.scene.group ?? ""} / ${selected}`}
              </Text>
            </View>
            <View
              testID="toggle-theme"
              onPress={() => setDark((now) => !now)}
              style={{
                paddingHorizontal: 10,
                height: 28,
                justifyContent: "center",
                borderRadius: 6,
                borderWidth: 1,
                borderColor: theme.border,
                hoverBackgroundColor: theme.hover,
              }}
            >
              <Text style={{ fontSize: 12, color: theme.text }}>{dark ? "Light" : "Dark"}</Text>
            </View>
          </View>
          {fills ? (
            <View style={{ flex: 1, minHeight: 0 }}>
              <Component key={selected} seed={entry?.seed ?? 1} />
            </View>
          ) : (
            <ScrollView testID="preview" style={{ flex: 1 }}>
              <View style={{ padding: wide ? 24 : 16 }}>
                <Component key={selected} seed={entry?.seed ?? 1} />
              </View>
            </ScrollView>
          )}
        </View>
        {/* The overlay layer, over everything: scenes portal their menus and dialogs into it. */}
        <View
          ref={setLayer}
          style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0 }}
        />
      </View>
    </ShellContext.Provider>
  );
}

if (import.meta.main) {
  // Arguments: [host-binary] [entry], in either order.
  const args = Bun.argv.slice(2).filter((arg) => arg !== "");
  const names = listScenes();
  const initial = args.find((arg) => names.includes(arg));
  // A path, not a URL's pathname, which would keep a space as %20.
  const target = `${join(import.meta.dir, "../../../../crates/mirin-metal/target")}/`;
  const binary =
    args.find((arg) => arg.includes("/")) ??
    [`${target}release/mirin-metal-host`, `${target}debug/mirin-metal-host`].find(existsSync) ??
    "";
  const transport = spawnNativeHost(binary, { title: "scenes", width: 1280, height: 800 });
  transport.onClose(() => process.exit(0));
  render(<Scenes initial={initial} />, transport);
}
