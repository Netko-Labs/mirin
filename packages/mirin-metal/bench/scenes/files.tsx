/**
 * A file browser: a tree of folders indented by depth in a scroll view, a
 * breadcrumb whose middle parts shrink and cut first, files in a grid of
 * content-sized columns, and a details panel (narrow: none).
 */

import { useState } from "react";
import { ScrollView, Text, View } from "../../src/index.ts";
import { Badge, Icon } from "./parts.tsx";
import { pick, sentence, useShell, words } from "./theme.ts";

interface Entry {
  name: string;
  depth: number;
  folder: boolean;
}

function tree(seed: number): Entry[] {
  const out: Entry[] = [];
  const walk = (depth: number, at: number): void => {
    const count = depth === 0 ? 6 : 2 + pick(at, 3);
    for (let index = 0; index < count; index += 1) {
      const id = at * 7 + index;
      const folder = depth < 3 && pick(id, 3) !== 0;
      out.push({ name: words(id, 1 + pick(id + 1, 2)).replaceAll(" ", "-"), depth, folder });
      if (folder && depth < 2) walk(depth + 1, id);
    }
  };
  walk(0, seed);
  return out;
}

export function Files({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const [picked, setPicked] = useState(2);
  const entries = tree(seed);
  const files = Array.from({ length: 16 }, (_, index) => seed * 30 + index);
  return (
    <View style={{ flex: 1, flexDirection: "row", minHeight: 0 }}>
      <ScrollView
        testID="files-tree"
        style={{ width: wide ? 240 : 180, borderRightWidth: 1, borderColor: theme.border }}
      >
        <View style={{ padding: 6 }}>
          {entries.map((entry, index) => (
            <View
              key={index}
              onPress={() => setPicked(index)}
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 6,
                height: 24,
                paddingLeft: 6 + entry.depth * 14,
                paddingRight: 6,
                borderRadius: 5,
                backgroundColor: index === picked ? theme.accentSoft : undefined,
                hoverBackgroundColor: theme.hover,
              }}
            >
              <Icon
                name={entry.folder ? "folder" : "file"}
                size={14}
                color={entry.folder ? theme.accent : theme.muted}
              />
              <View style={{ flex: 1, minWidth: 0 }}>
                <Text numberOfLines={1} style={{ fontSize: 12, color: theme.text }}>
                  {entry.name}
                </Text>
              </View>
            </View>
          ))}
        </View>
      </ScrollView>
      <View style={{ flex: 1, minWidth: 0, padding: 14, gap: 12 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
          {["home", words(seed, 3), words(seed + 1, 4), words(seed + 2, 2), "current"].map(
            (part, index, all) => (
              <View
                key={index}
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 4,
                  minWidth: 0,
                  flexShrink: index === 0 || index === all.length - 1 ? 0 : 1,
                }}
              >
                <View style={{ minWidth: 0 }}>
                  <Text
                    numberOfLines={1}
                    style={{
                      fontSize: 13,
                      color: index === all.length - 1 ? theme.text : theme.muted,
                    }}
                  >
                    {part}
                  </Text>
                </View>
                {index < all.length - 1 ? <Icon name="chevron" size={12} /> : null}
              </View>
            ),
          )}
        </View>
        <ScrollView testID="files-grid" style={{ flex: 1 }}>
          <View
            style={{
              display: "grid",
              gridTemplateColumns: ["max-content", { min: 0, max: "1fr" }, "max-content", "auto"],
              columnGap: 14,
              rowGap: 2,
              alignItems: "center",
            }}
          >
            {files.flatMap((file, index) => [
              <Icon key={`i${file}`} name={index % 4 === 0 ? "folder" : "file"} size={16} />,
              <View key={`n${file}`} style={{ minWidth: 0, paddingVertical: 4 }}>
                <Text
                  numberOfLines={1}
                  style={{ fontSize: 13, color: theme.text }}
                >{`${words(file, 3).replaceAll(" ", "_")}.${["ts", "md", "png", "json"][index % 4]}`}</Text>
              </View>,
              <Text
                key={`s${file}`}
                style={{ fontSize: 12, color: theme.muted, fontFamily: "monospace" }}
              >{`${pick(file, 990) + 10} KB`}</Text>,
              // An `auto` track: the column is as wide as its widest word allows.
              <Text key={`d${file}`} style={{ fontSize: 12, color: theme.muted }}>
                {words(file + 4, 1 + pick(file, 4))}
              </Text>,
            ])}
          </View>
        </ScrollView>
      </View>
      {wide ? (
        <View
          style={{
            width: 230,
            padding: 14,
            gap: 10,
            borderLeftWidth: 1,
            borderColor: theme.border,
          }}
        >
          <View
            style={{
              height: 110,
              borderRadius: 8,
              backgroundColor: theme.panel,
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <Icon name="file" size={42} />
          </View>
          <Text style={{ fontSize: 14, fontWeight: "600", color: theme.text }}>
            {entries[picked]?.name ?? ""}
          </Text>
          <View style={{ flexDirection: "row", gap: 4, flexWrap: "wrap" }}>
            <Badge>{entries[picked]?.folder ? "folder" : "file"}</Badge>
            <Badge tone="accent">{`depth ${entries[picked]?.depth ?? 0}`}</Badge>
          </View>
          <Text style={{ fontSize: 12, color: theme.muted }}>{sentence(seed + picked, 20)}</Text>
          {["Size", "Modified", "Owner", "Kind"].map((label, index) => (
            <View
              key={label}
              style={{ flexDirection: "row", justifyContent: "space-between", gap: 8 }}
            >
              <Text style={{ fontSize: 12, color: theme.muted }}>{label}</Text>
              <Text style={{ fontSize: 12, color: theme.text }}>
                {words(seed + picked + index, 1)}
              </Text>
            </View>
          ))}
        </View>
      ) : null}
    </View>
  );
}
