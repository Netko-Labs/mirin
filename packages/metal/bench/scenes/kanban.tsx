/**
 * A board: columns side by side in a view that scrolls across, each a scroll
 * view of its own of cards (tags that wrap, a title, avatars that overlap,
 * shadows), and an empty column with its notice centered.
 */

import { ScrollView, Text, View } from "../../src/index.ts";
import { Avatar, Badge } from "./parts.tsx";
import { pick, sentence, useShell, words } from "./theme.ts";

const COLUMNS = ["Backlog", "Next", "In progress", "Review", "Shipped", "Blocked"];
const TAGS = ["layout", "text", "scroll", "a11y", "gpu", "input", "docs"];

export function Kanban({ seed }: { seed: number }) {
  const { theme, wide } = useShell();
  const width = wide ? 264 : 232;
  return (
    <ScrollView testID="kanban-board" style={{ flex: 1, overflow: "scroll-x" }}>
      <View
        style={{
          flexDirection: "row",
          gap: 12,
          padding: 16,
          alignItems: "stretch",
          height: "100%",
        }}
      >
        {COLUMNS.map((column, columnIndex) => {
          const count = columnIndex === COLUMNS.length - 1 ? 0 : 3 + pick(seed + columnIndex, 7);
          return (
            <View
              key={column}
              style={{ width, gap: 8, padding: 8, borderRadius: 10, backgroundColor: theme.panel }}
            >
              <View
                style={{ flexDirection: "row", alignItems: "center", gap: 6, paddingHorizontal: 4 }}
              >
                <View
                  style={{
                    width: 8,
                    height: 8,
                    borderRadius: 4,
                    backgroundColor: columnIndex % 2 ? theme.warning : theme.accent,
                  }}
                />
                <Text style={{ fontSize: 13, fontWeight: "600", color: theme.text }}>{column}</Text>
                <View style={{ marginLeft: "auto" }}>
                  <Text style={{ fontSize: 12, color: theme.muted }}>{count}</Text>
                </View>
              </View>
              {count === 0 ? (
                // Centered in its column, longer than the column is wide.
                <View
                  style={{
                    flex: 1,
                    alignItems: "center",
                    justifyContent: "center",
                    padding: 12,
                    gap: 4,
                  }}
                >
                  <Text style={{ fontSize: 13, fontWeight: "500", color: theme.muted }}>
                    Nothing here
                  </Text>
                  <Text style={{ fontSize: 12, color: theme.faint, textAlign: "center" }}>
                    {sentence(seed + 99, 20)}
                  </Text>
                </View>
              ) : (
                <ScrollView style={{ flex: 1 }}>
                  <View style={{ gap: 8 }}>
                    {Array.from({ length: count }, (_, index) => {
                      const card = seed * 40 + columnIndex * 9 + index;
                      return (
                        <View
                          key={card}
                          onPress={() => {}}
                          style={{
                            gap: 8,
                            padding: 10,
                            borderRadius: 8,
                            borderWidth: 1,
                            borderColor: theme.border,
                            backgroundColor: theme.raised,
                            hoverBackgroundColor: theme.hover,
                            shadow: index % 3 === 0 ? "md" : "xs",
                          }}
                        >
                          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 4 }}>
                            {Array.from({ length: 1 + pick(card, 4) }, (_, tag) => (
                              <Badge key={tag} tone={tag === 0 ? "accent" : "muted"}>
                                {TAGS[(card + tag) % TAGS.length] ?? ""}
                              </Badge>
                            ))}
                          </View>
                          <Text style={{ fontSize: 13, color: theme.text }}>
                            {sentence(card, 12)}
                          </Text>
                          <View style={{ flexDirection: "row", alignItems: "center" }}>
                            {Array.from({ length: 1 + pick(card + 2, 3) }, (_, who) => (
                              <View
                                key={who}
                                style={{
                                  marginLeft: who === 0 ? 0 : -6,
                                  borderRadius: 12,
                                  borderWidth: 2,
                                  borderColor: theme.raised,
                                }}
                              >
                                <Avatar seed={card + who} size={20} label={words(card + who, 1)} />
                              </View>
                            ))}
                            <View style={{ marginLeft: "auto" }}>
                              <Text
                                style={{
                                  fontSize: 11,
                                  color: theme.faint,
                                  fontFamily: "monospace",
                                }}
                              >{`#${card}`}</Text>
                            </View>
                          </View>
                        </View>
                      );
                    })}
                  </View>
                </ScrollView>
              )}
            </View>
          );
        })}
      </View>
    </ScrollView>
  );
}
